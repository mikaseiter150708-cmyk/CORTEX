# 09 · Visualisierung & Animation (Partikel-Engine, Formen, Antworten, Signature-Momente)

> Teil der CORTEX-Bauspezifikation. Grundlage und verbindlich: `CORTEX_Prompt.md` §9.3b, §9.3c, §9.3d, §9.4, §11 (im Folgenden „Grundlage“). Dieses Dokument baut diese Abschnitte etwa zehnfach aus. Es benennt nichts um und widerspricht der Grundlage nicht. Wo die Grundlage etwas offenlässt, steht hier eine Entscheidung; Abweichungen in der Umsetzung kommen begründet in `docs/DECISIONS.md`.
>
> **Abgrenzung:** Design-Tokens, Typografie, Panel-Layout, Bildschirme und Texte der Oberfläche stehen in `08_design_bildschirme.md`. Hier wird nur per Token-Name verwiesen (z. B. `--bg`, `--line`, `--line-strong`, `--text`, `--text-2`, `--text-3`, `--active-bg`, Space-Farben `violet · lilac · magenta · pale · periwinkle · green · pink`, Lesson-Farbe `lesson` = #FF3B6B, Bewegungs-Token `--ease` = cubic-bezier(.22,.61,.36,1), `--dur-ui` = 180 ms, `--dur-morph` = 1200 ms). Datenfelder und Tabellen stammen aus `03_datenmodell.md`, der Recall-Ablauf aus `05_gedaechtnis_recall.md`, Siegel und Blöcke aus `06_siegel_sicherheit.md`, CLI/MCP aus `07_mcp_cli_proxy_technik.md`.
>
> **Sprache:** Erklärungen Deutsch, Code und Bezeichner Englisch, sichtbare UI-Texte Englisch (Grundlage §0).

---

## 0. Leitsätze für die ganze Engine

1. **Ein Nebel, viele Formen.** Es gibt genau eine Partikelmenge. Jede Form (FORM) und jede Antwort (ANSWERS) ist nur eine andere Anordnung derselben Partikel. Darum gibt es nie einen leeren Frame zwischen zwei Ansichten (Grundlage §9.3b „Übergänge wie ein Schnitt“).
2. **Ein Punkt = ein echtes Objekt.** Jeder Record ist ein Punkt (Grundlage §2). Notes, Facts, Lessons, Entities (Hubs), Directions und Dead Ends sind zusätzliche Punkte derselben Menge mit einem anderen `layer`. Dekorative Partikel ohne Datenbezug gibt es nicht: Die Farbe kommt nur aus den Daten (Grundlage §9.1). Einzige Ausnahme sind kurzlebige Effekt-Funken von Signature-Animationen (§9), die immer einen echten Ursprung und ein echtes Ziel haben.
3. **Physik statt Kurven.** Partikel, Kamera und grosse UI-Elemente bewegen sich über Federn (Masse, Steifigkeit, Dämpfung) und Strömungsfelder (Curl-Noise). Easing-Kurven gibt es nur für Deckkraft und für reine UI-Mikrobewegungen über `--ease`.
4. **Ehrliche Zahlen.** Jede Antwort zählt aus den vollständigen Daten im Worker, nie aus den sichtbaren Partikeln. Werden Partikel zusammengefasst (LOD, §1.13), steht das in der Legende („1 dot ≈ 12 entries“).
5. **Flüssigkeit ist heilig.** 60 fps immer, 120 fps auf ProMotion. Der Qualitätsregler (§1.15) opfert zuerst Bloom und andere Post-Effekte, dann Partikelzahl, nie die Bildrate.
6. **Alles messbar, alles abspielbar.** Jede Signature-Animation ist per `cortex demo <name>` auslösbar, deterministisch reproduzierbar (feste Saat, virtuelle Uhr) und liefert Frame-Statistiken als JSON (§12).

---

## 1. Engine-Architektur

### 1.1 Module und Ordner

```
src/canvas/
  engine/
    Engine.ts              // public facade, owns backend, scene, frame loop
    backend/
      detect.ts            // feature detection, backend choice (§1.2)
      webgpu/              // WGSL compute + render pipelines
      webgl2/              // GLSL ES 3.00, ping-pong textures, TF fallback
      canvas2d/            // last-resort fallback (static, max 20k points)
    sim/                   // particle state, forces, uniforms, integrator
    render/                // points, lines, ribbons, overlays (searchlight, beam, lightning)
    post/                  // bloom, dof, chroma, grain, glitch, composite
    pick/                  // GPU id buffer, async readback, probes
    lod/                   // aggregation tiers, representative sampling
    quality/               // governor (§1.15), frame stats
    camera/                // spring camera, controls, paths (§2)
    morph/                 // targets, stagger, arrangement blend (§3, §4)
  layouts/                 // shared TS types for layout requests/results
  labels/                  // DOM label overlay + collision solver (§1.10)
  answers/                 // per-answer adapters: data -> marks -> particle targets (§6)
  plaintext/               // question/answer sentence engine (§7)
  director/                // central animation director (§8)
  signatures/              // one module per signature animation (§9)
  sound/                   // Web Audio synth (§10)
  record/                  // demo film mode client side (§11)
workers/
  viz-store.worker.ts      // columnar data store, filters, aggregation, counts
  layout.worker.ts         // all form/answer layouts (pool of 2–4)
  anatomy.worker.ts        // brain mesh build + Poisson sampling (cached)
  lens.worker.ts           // umap-js / PCA for the lens side
  search-index.worker.ts   // trigram index for <16 ms keystroke highlight
```

Abhängigkeiten nur von oben nach unten: `signatures` → `director` → `engine`. Die React-Schicht (`src/canvas/CanvasView.tsx`) spricht nur mit der Fassade `Engine` und dem `Director`, nie direkt mit Shadern.

### 1.2 Backends und Feature-Erkennung

Die App läuft in Tauri 2 auf WKWebView (macOS 13+). WebGPU ist dort erst ab neueren Systemen verfügbar, darum ist **WebGL2 die verbindliche Basis**, die alles können muss. WebGPU ist ein schnellerer Pfad mit identischem Ergebnis.

Erkennung beim Start (`detect.ts`), Ergebnis wird in `settings` unter `viz.backend.detected` gecacht und bei jedem Start neu geprüft (Dauer < 30 ms):

| Reihenfolge | Backend | Bedingung | Simulation | Bemerkung |
|---|---|---|---|---|
| 1 | `webgpu` | `navigator.gpu` vorhanden, `requestAdapter({powerPreference:'high-performance'})` liefert Adapter, `maxStorageBufferBindingSize ≥ 128 MiB`, `maxComputeWorkgroupSizeX ≥ 256` | Compute-Shader (WGSL), Storage-Buffer | Bevorzugt, wenn Settings „Renderer: Auto“ |
| 2 | `webgl2-pingpong` | WebGL2-Kontext + `EXT_color_buffer_float` + `OES_texture_float_linear` (nur für Bloom optional) | Fragment-Shader schreibt in zwei RGBA32F-Texturen (MRT), Ping-Pong | Standard auf älteren Macs |
| 3 | `webgl2-tf` | WebGL2 ohne `EXT_color_buffer_float` | Transform Feedback in Vertex-Buffer | Gleiche Kräfte, Ziele über Buffer statt Texturen |
| 4 | `canvas2d` | kein WebGL2 | CPU, 30 fps, keine Post-Effekte, max. 20.000 Punkte | Zeigt oben dezent „Low power view“; alle Antworten bleiben lesbar |

Regeln:
- Kontext-Attribute WebGL2: `{ antialias:false, alpha:false, depth:false, stencil:false, premultipliedAlpha:true, preserveDrawingBuffer:false, powerPreference:'high-performance', desynchronized:true }`. Antialiasing entsteht in den Shadern (weiche Sprites, AA-Linien).
- Ein Wechsel des Backends zur Laufzeit (Settings → Performance → Renderer: Auto / WebGPU / WebGL2) baut die Engine neu auf; die Zustände (Formen, Kamera, Auswahl) bleiben im `VizStore` und werden ohne Boot-Animation wieder angezeigt (Überblendung 240 ms).
- **Kontextverlust** (`webglcontextlost`, `device.lost`): Frame-Schleife stoppt, Canvas zeigt das letzte Bild gedimmt, Statuszeile „Display restarting“. Wiederaufbau aus dem `VizStore`, Partikel starten an ihren Zielpositionen (kein Boot). Muss in < 1,5 s fertig sein; Test §13.
- **120 Hz:** WKWebView drosselt `requestAnimationFrame` standardmässig auf 60 Hz. Beim Erstellen des Webviews setzt die Rust-Seite die WebKit-Präferenz, die Seiten-Updates nahe 60 fps bevorzugt, auf `false` (private `WKPreferences`-Einstellung über `objc2`). Ist das nicht möglich, läuft die App mit 60 fps und vermerkt das in `docs/DECISIONS.md`. Die Engine erkennt die tatsächliche Rate selbst (§1.15).

### 1.3 Datenfluss DB → Worker → GPU

```
SQLCipher DB ──(Rust: viz_snapshot / viz_delta)──► Tauri channel (binary)
      │                                                    │
      │                                             viz-store.worker
      │                                   columnar arrays, filters, counts
      │                                                    │
      │                      layout.worker pool ◄──────────┤ (requests with version ids)
      │                             │                      │
      │                   Float32Array targets      Uint8/Uint32 attributes
      │                             └──────► main thread (transfer, zero copy)
      │                                              │
      └──── viz_cache (lens coords, brain samples)   Engine.upload(range) ──► GPU
```

**Snapshot.** Beim Öffnen des Canvas ruft das Frontend den Tauri-Befehl `viz_snapshot(corpus_version)` auf. Die Rust-Seite streamt die Spalten aller sichtbaren Objekte (Records und abgeleitete Layer, ohne „Not mine“, ohne ausgeschlossene Quellen, ohne vergessene Inhalte) über einen `tauri::ipc::Channel` als rohe Little-Endian-Bytes in Blöcken zu 65.536 Zeilen. Der erste Block erscheint sofort im Canvas („progressive first paint“), der Rest fliegt nach („Living files are loading.“).

Spaltenformat pro Block (Header 32 Byte: Magic `CXV1`, Version, Zeilenzahl, Offset, Spaltenmaske), danach Spalten hintereinander, jede auf 8 Byte ausgerichtet:

| Spalte | Typ | Inhalt |
|---|---|---|
| `oid` | u32 | Engine-Index des Objekts (stabil über die Sitzung) |
| `ref` | u64 | Datenbank-ID (Record-ID oder Objekt-ID; Typ aus `layer`) |
| `layer` | u8 | 0 Record, 1 Chunk-Hub (unbenutzt), 2 Fact, 3 Note, 4 Lesson, 5 Preference, 6 Decision, 7 Entity, 8 Direction, 9 Dead End, 10 Conversation (Proto-Krone, §5.1.6) |
| `t` | f64 → f32 | `created_at` als Tage seit `corpus_t0` (f32 reicht: Auflösung ≈ 10 s über 5 Jahre) |
| `hour`, `weekday` | u8, u8 | aus `records.hour/weekday` (lokale Zeit) |
| `space` | u16 | Index in Space-Tabelle, 0xFFFF = Unsorted |
| `project` | u16 | Index, 0xFFFF = keins |
| `folder` | u16 | Auto-Ordner (§5.9b Grundlage), 0xFFFF = Inbox |
| `conversation` | u32 | Index |
| `source` | u8 | Quellenart (Claude Code, Claude.ai, ChatGPT, Gemini, Markdown, PDF, …) |
| `speaker` | u8 | user, assistant, machine, other |
| `kind` | u8 | question … log (Grundlage §2) |
| `author` | u8 | human, machine, quoted |
| `reaction` | u8 | none, kept, rejected, revised, followed |
| `sealState` | u8 | 0 offen, 1 sealed, 2 stamped-pending, 3 stamped-confirmed, 4 broken; Bit 7 = verified (live erfasst) vs. claimed |
| `tokens` | u16 | gekappt bei 65.535 |
| `hub` | f16 | Hub-Score 0–1 |
| `strength` | f16 | Gedächtnis-Stärke (§5.8 Grundlage) |
| `lens` | f32×3 | Bedeutungs-Koordinaten (§4.2), NaN = noch nicht berechnet |
| `cluster` | u16 | Themen-Cluster für Clusters/lens |

Das sind 56 Byte pro Objekt; 1 Mio Objekte = 56 MB im Worker-Speicher. **Kein Text** wird in den Viz-Store übertragen. Texte (Tooltip-Auszug, Labels) holt das Frontend gezielt per `viz_text(ids[])` (≤ 200 IDs pro Aufruf, < 5 ms), Ergebnis in einem LRU-Cache mit 2.000 Einträgen.

**Delta.** Während Imports und Gedächtnis-Jobs sendet die Rust-Seite höchstens alle 250 ms ein `viz_delta` mit `added`, `changed` (nur geänderte Spalten) und `removed` (Forget, Not mine, Ausschluss). Der Store wendet es an, erhöht `dataVersion` und benachrichtigt Layouts. Layouts werden inkrementell nachgeführt, wo es geht (Tabelle in §1.4), sonst vollständig neu berechnet und gemorpht.

**Versionierung.** Jede Layout-Anfrage trägt `(dataVersion, viewSpecHash)`. Ergebnisse mit veralteter Version werden verworfen. Es läuft höchstens eine Anfrage pro Form gleichzeitig; neue Anfragen ersetzen wartende (latest-wins).

**Cache.** Teure, deterministische Ergebnisse liegen verschlüsselt in der DB-Tabelle `viz_cache(key TEXT PRIMARY KEY, version INTEGER, blob BLOB, created_at)` (Abstimmung mit 03; der Inhalt ist abgeleitet und darf jederzeit gelöscht werden): Gehirn-Mesh und Poisson-Proben (§5.1), lens-Koordinaten (§4.2), Cluster-Zuordnungen. Schlüssel enthalten Embedding-Modell, Korpus-Version und Generator-Version.

### 1.4 Layout-Worker und Zeitbudgets

Jede Form und jede Antwort ist eine reine Funktion `layout(store, viewSpec) → LayoutResult`:

```ts
interface LayoutResult {
  version: { data: number; spec: string };
  count: number;                 // number of particles that take part
  target: Float32Array;          // 4 floats per oid: x, y, z, alpha (alpha 0 = parked)
  procedural?: Float32Array;     // optional 4 floats per oid for shader-driven targets (§5.1.5)
  color: Uint8Array;             // palette index per oid
  size: Float32Array;            // size multiplier per oid
  group: Uint32Array;            // group id per oid (aggregation, labels, stagger)
  anchors: GroupAnchor[];        // centroid, radius, label text key, priority
  marks?: MarkGeometry;          // axes, gridlines, ribbons, arcs for the line renderer
  bounds: { min: Vec3; max: Vec3 };
  sentenceInputs: Record<string, number | string>; // for plaintext engine (§7)
}
```

Budgets (M1, 100.000 Objekte, Worker, ohne Transfer; Transfer ist zero-copy über `postMessage(…, [buffers])`):

| Layout | Erstberechnung | Inkrementell (1.000 neue) | Hinweis |
|---|---|---|---|
| Grid | ≤ 15 ms | ≤ 2 ms (append) | reine Index-Arithmetik |
| Ribbon | ≤ 40 ms | ≤ 5 ms | Dichte-Histogramm 256×64 |
| Wheel | ≤ 25 ms | ≤ 3 ms | |
| Spheres / Bubbles | ≤ 30 ms | ≤ 4 ms | packSiblings nur über Gruppen |
| Shells | ≤ 30 ms | ≤ 4 ms | |
| Clusters 2D/3D | ≤ 120 ms | ≤ 10 ms (lokal), voll bei > 2 % neuen Gruppen | d3-hierarchy pack |
| Folders | ≤ 35 ms | ≤ 4 ms | nur sichtbare Zeilen erzeugen Partikel-Ziele |
| Anatomy | ≤ 250 ms (Mesh aus Cache) | ≤ 15 ms (Reserve-Slots, §5.1.4) | Mesh-Neubau 1,5–3 s einmalig |
| Answers (je) | ≤ 60 ms | ≤ 8 ms | Aggregation zuerst, Partikel-Füllung danach |

Wird ein Budget überschritten, misst der Worker das und liefert trotzdem; der Main-Thread zeigt bis dahin die alte Form (nie leer). Überschreitungen landen im Performance-Log (`docs/PERF.md` im Testlauf).

### 1.5 Partikel-Zustand und Attribut-Layout

Jedes Objekt hat einen festen Engine-Index `oid`. Die GPU hält pro `oid`:

| Puffer / Textur | Format | Bytes | Inhalt |
|---|---|---|---|
| `statePos` ×2 (Ping-Pong) | RGBA32F | 2 × 16 | xyz Position, w = Phase (für Funkeln/Pendel) |
| `stateVel` ×2 | RGBA32F | 2 × 16 | xyz Geschwindigkeit, w = Helligkeits-Impuls (klingt ab) |
| `targetA` | RGBA32F | 16 | vorheriges Ziel xyz, w = Alpha-Ziel A |
| `targetB` | RGBA32F | 16 | aktuelles Ziel xyz, w = Alpha-Ziel B (bei prozeduralem Ziel: Parameter, §5.1.5) |
| `targetL` | RGBA32F | 16 | lens-Ziel xyz (nur Anatomy-Mischung, §4), w = Gruppen-ID als Float |
| `meta` | RGBA32UI | 16 | x = `oid`; y = colorA(8) · colorB(8) · flags(16); z = packHalf2x16(size, delay); w = floatBitsToUint(t) |
| `highlight` | R8 | 1 | Such-/Recall-Treffer-Stärke 0–255 (separat, schnell aktualisierbar) |

Summe **129 Byte pro Partikel**. Speicher: 100k → 12,9 MB; 200k → 25,8 MB; 262.144 (Maximum, Textur 1024 × 256) → 33,8 MB. Texturbreite ist fest 1024, Höhe wächst in Schritten von ×1,5 (Kopie per `blitFramebuffer` bzw. `copyBufferToBuffer`), damit Importe nicht jede Sekunde neu allokieren.

`flags` (16 Bit):

| Bit | Name | Bedeutung |
|---|---|---|
| 0 | `SELECTED` | ausgewählt |
| 1 | `HOVER` | unter dem Cursor |
| 2 | `LESSON` | Lesson-Punkt, pulsiert (§5.1.3) |
| 3 | `DIMMED` | durch Filter/Quiet/Suche gedimmt |
| 4 | `HIDDEN` | nicht im aktuellen Zeitfenster/Filter |
| 5 | `VERIFIED` | live erfasst (volles Siegel) vs. importiert (hohles Siegel) |
| 6 | `PROCEDURAL` | Ziel wird im Shader aus Parametern berechnet (Rückenmark, Nervenäste) |
| 7 | `AGGREGATE` | Repräsentant einer LOD-Gruppe (§1.13) |
| 8 | `DARK` | dunkler Einschluss (Dead End in Strata) – wird im Dark-Pass gezeichnet |
| 9 | `HUB` | Hub, Label-Kandidat |
| 10–11 | `AUTHOR` | 0 human, 1 machine, 2 quoted |
| 12 | `NEW` | in den letzten 2 s angekommen (Ankunfts-Blitz) |
| 13–15 | reserviert | |

Flags werden als Ganzes per `texSubImage2D` für zusammenhängende Bereiche aktualisiert; einzelne Bits ändern sich häufig (Hover, Auswahl) und laufen deshalb über eine kleine **Override-Liste** in einem Uniform-Block (max. 64 `oid` mit OR/AND-Masken), damit Hover nie einen Textur-Upload braucht.

**Paletten:** Farbe ist ein Index in eine Lookup-Textur `paletteLUT` (RGBA8, 256 × 16): Zeile = Palette (7 Paletten aus Grundlage §10.12d: Violet Nebula = Standard, Lava, Ocean, Aurora, Mono, Ember, Spectrum; plus Sonderzeilen für Origins, Seals, Directions-Status). Paletten- oder Theme-Wechsel ändern nur die LUT-Zeile → sofort, morphbar (Farbe A → B über `progress`). Die Farbwerte selbst kommen aus 08.

### 1.6 Simulation: Kräfte und Integrator

Feste Simulationsschrittweite `h = 1/120 s`. Bei 60-Hz-Anzeige zwei Teilschritte pro Frame, bei 120 Hz einer. Fällt ein Frame aus, werden höchstens 4 Teilschritte nachgeholt, der Rest der Zeit verworfen (kein „Spiral of death“).

Semi-impliziter Euler pro Partikel `i` (Masse `m = 1`):

```
anchor  = morphAnchor(i, progress, s)                  // §3.3, §4
F       = -k (x - anchor) - c v                        // spring to anchor
        + A_curl(t) * curl(x * f_curl + t * τ_curl)    // ambient + morph flow (§1.7)
        + F_mouse(x)                                   // magnetism (§9.6)
        + Σ_w F_shock_w(x, t)                          // up to 8 shock waves (§9.5)
        + F_signature(x, t)                            // vortex, attractor, buoyancy … (per sequence)
v'      = v + h * F
v'      = v' * exp(-h * friction)                      // small extra drag, friction = 0.6/s
x'      = x + h * v'
```

Federparameter (m = 1; `c = 2 ζ √k`; Überschwingen `exp(-ζπ/√(1-ζ²))`; Einschwingzeit ≈ `4/(ζ√k)`):

| Preset | k [1/s²] | ζ | c | Überschwingen | Einschwingen | Verwendung |
|---|---|---|---|---|---|---|
| `hold` | 60 | 0,90 | 13,9 | 0,2 % | 0,57 s | Ruhe: Partikel am Platz halten |
| `morph` | 120 | 0,72 | 15,8 | 3,8 % | 0,51 s | Form-Wechsel, Einrasten mit leichtem Überschwingen |
| `snap` | 400 | 0,80 | 32,0 | 1,5 % | 0,25 s | Abbruch „fast“, Reduced-Motion-Endkorrektur |
| `shock` | 90 | 0,55 | 10,4 | 12,6 % | 0,77 s | Rückfedern nach Schockwelle |
| `pop` | 300 | 0,60 | 20,8 | 9,5 % | 0,38 s | Erscheinen beim Zeit-Scrubbing |
| `soft` | 30 | 1,00 | 11,0 | 0 % | 0,73 s | Kristallisation-Sog, Tropfen-Verschmelzen |

Stabilität: `k·h² ≤ 400/14.400 = 0,028` ≪ 1, stabil. Alle Parameter liegen als Uniforms vor und sind pro Partikelgruppe über die Gruppen-ID überschreibbar (Uniform-Array mit 32 Preset-Slots).

### 1.7 Curl-Noise

Geschwindigkeitsfeld ohne Quellen und Senken (Schwärme statt Klumpen): `curl(ψ)` mit dreikomponentigem Potenzial ψ aus drei versetzten 3D-Simplex-Noise-Feldern. Im Shader mit analytischen Ableitungen (Simplex-Noise mit Gradient, eine Auswertung liefert Wert + ∇), also drei Noise-Aufrufe pro Partikel und Oktave.

```
ψ(p) = ( N(p), N(p + (31.416, -47.853, 12.793)), N(p + (-233.145, -113.408, -185.31)) )
curl ψ = ( ∂ψz/∂y − ∂ψy/∂z,  ∂ψx/∂z − ∂ψz/∂x,  ∂ψy/∂x − ∂ψx/∂y )
```

Parameter (Layout-Einheiten: Formen sind auf eine Begrenzungskugel mit Radius 1 normiert):

| Zustand | Amplitude A | Frequenz f | Zeitfaktor τ | Oktaven | Wirkung |
|---|---|---|---|---|---|
| Ruhe (Full) | so, dass Auslenkung 0,3–1 px am Bildschirm ergibt: `A = 0,65 px · worldPerPixel · k_hold` | 1,8 | 0,05 | 1 | Punkte „leben“, ohne Form zu verwischen |
| Ruhe (Calm) | 0,35 × Full (≈ 0,3 px) | 1,8 | 0,03 | 1 | |
| Morph-Höhepunkt | 0,42 | 0,9 | 0,25 | 2 (Gewicht 1 / 0,45) | Schwärme, geschwungene Bahnen |
| Geburt / Funkenflug | 0,30 | 1,4 | 0,35 | 2 | Biolumineszenz-Aufstieg |
| Undo (rückwärts) | wie Morph, Vorzeichen −1, Zeit läuft rückwärts | | | | sichtbares Zurückspulen |
| Screensaver | 0,06 | 0,7 | 0,02 | 1 | sehr ruhiger Drift |

Die Ruhe-Amplitude ist an die Pixelgrösse gekoppelt (`worldPerPixel` aus der Kamera), damit das Leben beim Zoomen gleich bleibt und Punkte nie mehr als 1 px zittern. Morph-Amplitude folgt einer Hüllkurve (§3.4).

### 1.8 Shader-Skizzen

**WebGPU-Compute (WGSL), Simulationsschritt:**

```wgsl
struct Particle { pos: vec4f, vel: vec4f };
struct SimUniforms {
  h: f32, time: f32, progress: f32, arrangement: f32,
  curlAmp: f32, curlFreq: f32, curlTime: f32, friction: f32,
  mouse: vec4f,            // xyz world, w = strength (signed: + attract, - repel)
  mouseRadius: f32, mouseSpeed: f32, morphDuration: f32, staggerMax: f32,
  timeWindow: vec2f,       // scrubbing window in corpus days
  shockCount: u32, overrideCount: u32,
  shocks: array<vec4f, 8>, // xyz center, w = start time
  shockParams: array<vec4f, 8>, // radius speed, amplitude, width, kind
  cord: array<vec4f, 8>,   // spinal cord control points (procedural targets)
};
@group(0) @binding(0) var<storage, read>       src: array<Particle>;
@group(0) @binding(1) var<storage, read_write> dst: array<Particle>;
@group(0) @binding(2) var<storage, read>       tA: array<vec4f>;
@group(0) @binding(3) var<storage, read>       tB: array<vec4f>;
@group(0) @binding(4) var<storage, read>       tL: array<vec4f>;
@group(0) @binding(5) var<storage, read>       meta: array<vec4u>;
@group(0) @binding(6) var<uniform>             U: SimUniforms;
@group(0) @binding(7) var<storage, read>       springs: array<vec2f, 32>; // k, c per preset slot

@compute @workgroup_size(256)
fn step(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x; if (i >= arrayLength(&src)) { return; }
  var p = src[i]; let m = meta[i];
  let flags = m.y & 0xFFFFu;
  let delay = unpack2x16float(m.z).y;
  let anchor = morphAnchor(i, p, m, delay);          // §3.3 incl. arrangement blend + procedural
  let preset = springs[groupPreset(tL[i].w)];
  var f = -preset.x * (p.pos.xyz - anchor.xyz) - preset.y * p.vel.xyz;
  f += curlEnvelope(i, delay) * U.curlAmp * curlNoise(p.pos.xyz * U.curlFreq + U.time * U.curlTime);
  f += mouseForce(p.pos.xyz);
  for (var s = 0u; s < U.shockCount; s++) { f += shockForce(p.pos.xyz, s); }
  var v = (p.vel.xyz + U.h * f) * exp(-U.h * U.friction);
  let x = p.pos.xyz + U.h * v;
  let glow = p.vel.w * exp(-U.h * 3.0);               // brightness impulse decays (~330 ms)
  dst[i] = Particle(vec4f(x, p.pos.w + U.h), vec4f(v, glow));
}
```

**WebGL2 Ping-Pong (GLSL ES 3.00), Fragment-Shader über ein Vollbild-Dreieck in eine 1024×H-Fläche, MRT:**

```glsl
#version 300 es
precision highp float; precision highp int;
uniform highp sampler2D uPos, uVel, uTA, uTB, uTL;
uniform highp usampler2D uMeta;
uniform float uH, uTime, uProgress, uArrangement, uCurlAmp, uCurlFreq, uCurlTime, uFriction;
layout(location=0) out vec4 oPos;
layout(location=1) out vec4 oVel;
void main() {
  ivec2 c = ivec2(gl_FragCoord.xy);
  vec4 pos = texelFetch(uPos, c, 0), vel = texelFetch(uVel, c, 0);
  uvec4 m = texelFetch(uMeta, c, 0);
  vec3 anchor = morphAnchor(c, pos, m);           // same math as WGSL, shared via codegen
  vec3 f = -uK * (pos.xyz - anchor) - uC * vel.xyz;
  f += curlEnvelope(m) * uCurlAmp * curlNoise(pos.xyz * uCurlFreq + uTime * uCurlTime);
  f += mouseForce(pos.xyz) + shockForces(pos.xyz);
  vec3 v = (vel.xyz + uH * f) * exp(-uH * uFriction);
  oPos = vec4(pos.xyz + uH * v, pos.w + uH);
  oVel = vec4(v, vel.w * exp(-uH * 3.0));
}
```

Gemeinsame Funktionen (`curlNoise`, `morphAnchor`, `cordPoint`, `mouseForce`, `shockForce`) werden aus einer Quelle (`sim/shared.shader.ts`, Template-Strings mit `#if WGSL`-Blöcken) für beide Sprachen erzeugt. Ein Unit-Test vergleicht CPU-Referenzimplementierung (TypeScript) mit beiden Backends auf 1.000 Partikeln über 240 Schritte (max. Abweichung 1e-4, §13).

**Punkt-Render (Vertex-Shader, instanzierte Quads, 4 Vertices als Triangle-Strip pro Instanz):**

```glsl
#version 300 es
uniform highp sampler2D uPos, uVel; uniform highp usampler2D uMeta;
uniform sampler2D uPalette; uniform mat4 uView, uProj;
uniform vec2 uViewport; uniform float uDpr, uBaseSize, uStretch, uTime, uPaletteRow;
uniform float uColorMix;           // 0..1 colour morph A->B
uniform vec2 uTimeWindow;          // scrubbing
in vec2 aCorner;                   // (-1,-1) (1,-1) (-1,1) (1,1)
out vec2 vUv; out vec4 vColor; out float vDepth;
void main() {
  ivec2 c = ivec2(gl_InstanceID & 1023, gl_InstanceID >> 10);
  vec4 pos = texelFetch(uPos, c, 0); vec4 vel = texelFetch(uVel, c, 0);
  uvec4 m = texelFetch(uMeta, c, 0);
  vec4 clip = uProj * uView * vec4(pos.xyz, 1.0);
  // screen-space velocity for stretch (motion blur substitute)
  vec4 clipPrev = uProj * uView * vec4(pos.xyz - vel.xyz * (1.0/60.0), 1.0);
  vec2 sv = (clip.xy/clip.w - clipPrev.xy/clipPrev.w) * 0.5 * uViewport;
  float speedPx = length(sv);
  float stretch = 1.0 + min(uStretch * speedPx / 8.0, 5.0);       // max length 6x
  vec2 dir = speedPx > 0.01 ? sv / speedPx : vec2(1, 0);
  float sizePx = sizeOf(m, pos.w, clip.w) * uDpr;                   // §1.9
  vec2 offset = dir * aCorner.x * sizePx * stretch + vec2(-dir.y, dir.x) * aCorner.y * sizePx;
  gl_Position = clip + vec4(offset / uViewport * 2.0 * clip.w, 0, 0);
  vUv = aCorner; vDepth = clip.w;
  vColor = colorOf(m, vel.w, pos.w) / stretch;                      // energy conservation
}
```

**Punkt-Render (Fragment-Shader), zwei Ausgaben (Farbe, gewichtete Tiefe für DOF):**

```glsl
in vec2 vUv; in vec4 vColor; in float vDepth;
layout(location=0) out vec4 oColor;     // RGBA16F, additive
layout(location=1) out vec2 oDepthW;    // RG16F, additive: (depth*w, w)
void main() {
  float d2 = dot(vUv, vUv); if (d2 > 1.0) discard;
  float core = exp(-d2 * 9.0);
  float halo = exp(-d2 * 2.2) * 0.18;
  float a = (core + halo) * vColor.a;
  oColor = vec4(vColor.rgb * a, a);
  oDepthW = vec2(vDepth * a, a);
}
```

### 1.9 Punkt-Aussehen

- **Grösse** (CSS-Pixel vor `dpr`): Basis je Form (Anatomy Krone 2,6 px, Rückenmark 1,8 px, Nervenäste 1,4 px, Grid 3,0 px, Answers 2,2 px), mal `size`-Attribut (WHAT SHOWS → Size: Entries / Links / Hub score, abgebildet auf 0,7–2,6 per `sqrt`-Skala), mal Perspektive in 3D (`clamp(f / z, 0.5, 3.0)`). Unter 1,2 px wird nicht weiter verkleinert, sondern Alpha mit `(s/1,2)²` reduziert (keine flimmernden Subpixel).
- **Helligkeit/Dichte-Ausgleich:** Additive Mischung würde bei 100k Punkten ausbrennen. Basis-Alpha `α₀ = clamp(0,85 · √(20.000 / N_visible), 0,18, 0,85)`. Zusätzlich Auto-Belichtung: aus der kleinsten Bloom-Mip-Stufe wird die mittlere Luminanz gelesen (asynchron, 4 Frames Verzögerung), Ziel 0,18, Anpassung mit Zeitkonstante 1,2 s, Korrekturfaktor begrenzt auf [0,6; 1,6].
- **Funkeln:** `brightness *= 1 + 0,12 · sin(time · ω_i + φ_i)`, `ω_i ∈ [0,4; 1,4] rad/s` und `φ_i` aus `hash(oid)`. Selten (Wahrscheinlichkeit 1/4.000 pro Partikel und Sekunde) ein Aufblitzen auf 2× für 200 ms. In Calm: Amplitude 0,05, kein Aufblitzen. In Off: aus.
- **Lesson-Puls:** Punkte mit `LESSON` in Farbe `lesson`, Helligkeit `1 ± 0,15`, Periode 2,4 s, Grösse ×1,4.
- **Siegel-Zustand:** `VERIFIED` vs. importiert wird im Canvas nicht als Form gezeigt (zu klein), sondern nur im Tooltip-Siegelsymbol (voll/hohl) und in Seals.
- **Helle Themes** (Paper, Sepia aus 08): additive Mischung funktioniert auf hellem Grund nicht. Die Engine schaltet auf vormultipliziertes `over`-Blending, invertiert die Helligkeitsgewichtung (Kern dunkel, Halo transparent), Bloom aus, Korn auf 0,8 %. Das ist ein fester Modus pro Theme, kein Qualitätsregler-Schritt.

### 1.10 Linien, Bänder, Sehnen

**Links** (Toggle Links, Grundlage §11.1): instanzierte kubische Bezier-Kurven. Pro Instanz: `fromOid`, `toOid`, `weight`, `rel`. Die Endpunkte liest der Vertex-Shader live aus `statePos` → Linien folgen den Partikeln während jedes Morphs ohne CPU-Arbeit. Kontrollpunkte: in 2D senkrechter Versatz `0,18 · Länge` (Richtung aus `hash(linkId)`), in 3D Anhebung Richtung Formzentrum-Normale. Unterteilung im Vertex-Shader: `S = 12` Segmente (2D), 16 (3D); Triangle-Strip mit `2(S+1)` Vertices, Breite 1 px (Token `--line`-Stärke) plus 1 px AA-Saum über Distanz im Fragment-Shader.

- Deckkraft `α = (0,04 + 0,5 · w_norm) · linkLayerAlpha`, `w_norm = log(1+w)/log(1+w_max)`.
- Anzahl: Q5 120k, Q4 60k, Q3 30k, Q2 15k, Q1 6k, Q0 2k; sortiert nach Gewicht, Rest weggelassen (Legende „Showing strongest 60,000 of 212,400 links“).
- **Licht läuft die Linie entlang** (Klick, Recall): Puls-Tabelle in einer RGBA32F-Textur (max. 256 aktive Pulse): `linkIndex, t0, speed, colorIdx`. Fragment addiert `gauss((u - u_pulse)/0,04)` mit `u_pulse = (time - t0) · speed / länge`. Pulse werden nach Ablauf frei.

**Bänder und Flächen** (Stream, Flow, Chord-Ribbons, Ridgeline-Konturen): eigener `ribbonShader`, Dreiecksstreifen aus zwei Randkurven, die der Layout-Worker als Polylinie (max. 512 Stützstellen pro Band) liefert. Füllung sehr leicht (`α = 0,05–0,10`, Farbe der Gruppe), Randlinie 1 px. Die Partikel liegen darauf; die Fläche hilft nur dem Auge.

**Achsen, Gitter, Ringe** (Answers): Linien im `--line`-Token, Achsenbeschriftung als DOM-Labels (scharfe Typo), nie in WebGL gerastert.

### 1.11 Labels als DOM-Overlay mit Kollisionsvermeidung

Labels sind DOM-Elemente in einer Ebene über dem Canvas (`position:absolute; transform: translate3d()`), damit die Typo scharf bleibt (Grundlage §11.1). Arten: **Boxed Labels** (Cluster, Hubs, Regionen: 1-px-Rahmen, Versalien 9–10 px, Stil aus 08), **Achsen-Labels**, **Wert-Labels** (Counts-Toggle), **Tooltip** (Hover).

Ablauf pro Label-Update (15 Hz, zwischen den Updates nur Transform-Interpolation):

1. **Kandidaten:** Gruppen-Anker aus dem `LayoutResult` (statisch, CPU) plus Hub-Punkte, deren Position per **Probe-Readback** von der GPU kommt: Ein Mini-Pass sammelt die Positionen von bis zu 512 verfolgten `oid` in eine 512×1-Textur; `readPixels` in einen `PIXEL_PACK_BUFFER`, `fenceSync`, Auslesen im nächsten Frame (`getBufferSubData`, kein Stall). WebGPU: `copyBufferToBuffer` + `mapAsync`.
2. **Projektion** in Bildschirmkoordinaten; hinter der Kamera oder ausserhalb des Viewports + 40 px → verworfen.
3. **Priorität:** `prio = hubScore · 0,5 + log10(1 + count) · 0,35 + zoomRelevance · 0,15`, `zoomRelevance = clamp(projectedRadiusPx / 60, 0, 1)`. Bereits sichtbare Labels bekommen ×1,3 (Hysterese gegen Flackern), ausgewählte/gehoverte ×10.
4. **Greedy-Platzierung** in absteigender Priorität: Für jedes Label werden 8 Positionen um den Anker geprüft (N, NE, E, SE, S, SW, W, NW; Abstand 6 px), dazu bei Clustern „innen oben“. Kollisionstest gegen bereits platzierte Rechtecke über ein Raster-Hash (Zellen 64 px). Erste freie Position gewinnt; keine frei → Label entfällt.
5. **Obergrenze** nach Zoom: `maxLabels = clamp(round(viewportArea / 38.000), 12, 40)`.
6. **Ein- und Ausblenden:** Opazität 0 → 1 in `--dur-ui` (180 ms), aus in 120 ms; Positionswechsel federt (Framer-Motion-Feder 380/34).
7. **Budget:** ≤ 0,6 ms Main-Thread pro Update bei 500 Kandidaten (Test §13).

**Tooltip und Hover-Pfad** (Grundlage §9.3b): Das Kästchen weicht an den Rand der Form aus, statt den Punkt zu verdecken. Bestimmung: Bildschirm-Bounding-Box der aktuellen Form (aus `bounds` projiziert), Strahl vom Formzentrum durch den Punkt, Schnitt mit der Box + 24 px Abstand → Tooltip-Ankerposition; liegt sie ausserhalb des Viewports, wird auf die nächste Viewport-Kante geklemmt. Eine 1-px-Linie (`--text`, Deckkraft 0,7) verbindet Punkt und Kästchen-Ecke, gezeichnet als SVG im Overlay, Länge animiert 0 → 1 in 140 ms. Inhalt: Auszug 1–2 Zeilen, darunter „4 Jun 2026 · Inbox“, Siegelsymbol voll/hohl, bei Aggregaten „≈ 12 entries like this“.

### 1.12 GPU-Picking

- **ID-Pass:** gleiche Punkt-Geometrie, aber Ausgabe `oid + 1` in eine R32UI-Textur in halber Auflösung, Mindest-Pick-Grösse 6 CSS-px (kleine Punkte sind trotzdem treffbar), mit Tiefentest (3D: der vorderste gewinnt). Ein separater Durchgang für Link-Picking ist nicht nötig (Links sind nicht direkt auswählbar).
- **Wann:** nur wenn sich Maus, Kamera oder Partikel seit dem letzten ID-Pass bewegt haben; während Morphs höchstens jeden zweiten Frame.
- **Auslesen:** 5×5-Fenster um den Cursor asynchron (PBO + Fence bzw. `mapAsync`), Ergebnis ein Frame später. Gewinner: nicht leere ID mit kleinstem Abstand zur Mitte.
- **Budget:** Main-Thread-Arbeit für Hover < 2 ms bei 100k Punkten (Grundlage §11.1), GPU-Kosten ID-Pass ≤ 0,6 ms; sichtbare Hover-Latenz ≤ 2 Frames.
- **CPU-Gegenprobe (nur Tests und `canvas2d`):** Der Layout-Worker hält ein Raster-Hash der Zielpositionen; im Ruhezustand müssen GPU- und CPU-Pick übereinstimmen (Test §13).
- **Lasso und Rechteckauswahl** (`⇧`-Drag): Der ID-Pass wird für das Rechteck vollständig ausgelesen (max. 1024×1024 halbe Pixel, asynchron), eindeutige IDs → Auswahl.

### 1.13 Post-Processing-Kette

Reihenfolge pro Frame (alle Ziele in Render-Auflösung `renderScale × dpr`):

```
points (+dark pass) → lines/ribbons → overlays (searchlight, beam, lightning)
  → [HDR RGBA16F + depthW RG16F]
  → bloom (dual filter, mip chain)
  → dof (3D only)
  → composite: tone (soft clip) + bloom add + chromatic offset + glitch bands + grain
  → canvas (sRGB)
```

| Pass | Technik | Parameter | Kosten Q4, 2880×1800, M1 |
|---|---|---|---|
| **Dark-Pass** | Normales Alpha-Blending kleiner dunkler Scheiben (`--bg`, α 0,85) mit 1-px-Rand `--line-strong` | nur Punkte mit `DARK` (Dead Ends in Strata) | < 0,1 ms |
| **Bloom** | Halbe Auflösung, Downsample 13-Tap (Jimenez), 5 Mip-Stufen, Upsample mit 3×3-Tent, additiv zurück | Intensität 0,32, Radius 0,85, kein Schwellwert (HDR additiv); Calm 0,22; Off 0,15 | 1,1 ms |
| **DOF** | Circle of Confusion aus mittlerer Tiefe `depthW.r / depthW.g`; halbe Auflösung, 12-Tap-Poisson-Gather, Near/Far getrennt | Fokus = Kameraziel, Blende 0 (2D) bis 0,6 (3D), CoC max. 9 px | 0,9 ms (nur 3D) |
| **Velocity-Stretch** | im Punkt-Vertex-Shader (§1.8), kein eigener Pass | `uStretch` 1,0 Full, 0,4 Calm, 0 Off; Länge ≤ 6× | 0 |
| **Chromatischer Versatz** | radial, R nach aussen, B nach innen; `offset = chroma · (uv − 0,5) · |uv − 0,5| · 2` | Spitze 1–2 px (Grundlage §9.3d), nur während Übergängen | 0,15 ms |
| **Glitch-Bänder** | 3–6 horizontale Bänder, Höhe 2–14 px, x-Versatz ±2–8 px, +4 % Rauschen, nur auf der Partikel-Ebene | ≤ 250 ms (Grundlage §9.4) | 0,1 ms |
| **Korn** | 64×64 Blue-Noise-Textur, pro Frame zufälliger Offset, Luminanz ±1,5 % | abschaltbar (Settings → Display → Grain) | 0,1 ms |
| **Tone** | Soft-Clip nur über 1,0: `c' = c ≤ 1 ? c : 1 + (c−1)/(1+(c−1)·1,8)` | Farben bleiben bei normaler Dichte exakt die Token-Farben | in Composite |

Kein Vignetten-Effekt, keine Linsenreflexe, kein Glas (Grundlage §9.1).

### 1.14 LOD und Aggregation (100k bis 1 Mio)

Partikel-Budget `P_max` hängt von der Qualitätsstufe ab (§1.15): Q5 250k, Q4 200k, Q3 150k, Q2 100k, Q1 60k, Q0 30k.

| N (sichtbare Objekte) | Modus | Verhalten |
|---|---|---|
| N ≤ P_max | **voll** | jedes Objekt ein Partikel |
| P_max < N ≤ 4 · P_max | **repräsentativ** | pro Gruppe `m_g = max(min(n_g, 3), round(P_max · n_g / N))` Repräsentanten, geschichtete Stichprobe nach Zeit (Reservoir je Zeit-Bin), Gewicht `w_g = n_g / m_g`, Grösse `× (1 + 0,35 · log2 w_g)` (max. ×3), Flag `AGGREGATE` |
| N > 4 · P_max (bis 1 Mio) | **sichtabhängig** | wie repräsentativ, aber Budget wird nach Bildschirmfläche der Gruppe verteilt: sichtbare Gruppen erhalten 85 % des Budgets, ausserhalb 15 %; beim Zoomen (Kamera ruht 250 ms) Neuverteilung, neue Repräsentanten erscheinen mit `pop`-Feder, überzählige verblassen in 200 ms |

Regeln:
- Gruppen = Gruppierungsschlüssel der aktuellen Form (Ordner, Cluster, Zeit-Bin, Spalte, Zeile). In Anatomy: Region × Zeit-Bin (Krone), Zeit-Bin × Quelle (Rückenmark und Äste).
- Repräsentanten sind **echte Objekte**; Hover zeigt das echte Objekt plus „≈ w entries like this“; Klick auf Repräsentant mit `w > 1` zoomt auf die Gruppe (Drill-down) und verteilt das Budget neu.
- Zählungen, Sätze, Achsen und Legenden kommen immer aus dem vollen Store. Legende zeigt `1 dot ≈ w entries` (gerundeter Median aller `w_g`), sobald LOD aktiv ist.
- Wechselt die Gruppierung (Morph), bleiben Repräsentanten, deren Objekt auch in der neuen Gruppierung als Repräsentant gewählt wird, dieselben Partikel (Bevorzugung bei der Stichprobe: bereits aktive `oid` zuerst). So bleibt der Nebel über Morphs kontinuierlich.
- Die Worker-Seite hält immer alle N Objekte (56 MB bei 1 Mio). Layout-Arbeit läuft über Gruppen, nicht über alle Objekte: bei 1 Mio nur für die Repräsentanten (≤ 250k).

### 1.15 Frame-Budget und Qualitätsregler

**Budget pro Frame** (60 Hz → 16,7 ms; 120 Hz → 8,3 ms), M1, 100k Punkte, Fenster 1440×900 @2x, Stufe Q4:

| Posten | Zeit |
|---|---|
| Simulation (2 Teilschritte) | 1,6 ms GPU |
| Punkte (additiv, Überzeichnung) | 3,0 ms GPU |
| Linien/Bänder (60k Links) | 1,0 ms GPU |
| ID-Pass (wenn nötig) | 0,6 ms GPU |
| Bloom | 1,1 ms GPU |
| DOF (nur 3D) | 0,9 ms GPU |
| Composite + Chroma + Korn + Glitch | 0,5 ms GPU |
| **GPU gesamt** | **≤ 8,7 ms** |
| Engine-JS (Uniforms, Director, Probes) | ≤ 1,5 ms Main |
| Labels (15 Hz, amortisiert) | ≤ 0,4 ms Main |
| React/Framer Motion | ≤ 2,0 ms Main |
| **Main-Thread gesamt** | **≤ 4,0 ms** |

**Messung:** WKWebView bietet keine GPU-Timer-Queries für WebGL2. Darum misst der Regler die **Frame-Intervalle** über `requestAnimationFrame`-Zeitstempel. Die Bildschirmrate wird in den ersten 120 Frames als Median bestimmt (60 oder 120 Hz; neu bei Fensterwechsel auf anderen Bildschirm). Ein Frame gilt als verpasst, wenn sein Intervall > 1,5 × Periode ist. Wo WebGPU `timestamp-query` erlaubt, werden GPU-Zeiten zusätzlich protokolliert (nur Diagnose).

**Stufen** (Settings → Performance zeigt Auto + feste Wahl):

| Stufe | Partikel `P_max` | Bloom | DOF | Korn/Chroma/Glitch | Render-Skala | Links |
|---|---|---|---|---|---|---|
| Q5 Ultra | 250k | voll, 6 Mips | 16 Taps | an | 1,0 | 120k |
| Q4 High (Start) | 200k | halbe Aufl., 5 Mips | 12 Taps | an | 1,0 | 60k |
| Q3 | 150k | Viertel-Aufl., 4 Mips | 8 Taps | an | 1,0 | 30k |
| Q2 | 100k | aus | aus | Korn an, Chroma an | 1,0 | 15k |
| Q1 | 60k | aus | aus | nur Korn | 0,85 | 6k |
| Q0 | 30k | aus | aus | aus | 0,7 | 2k |

Reihenfolge der Opfer: zuerst Bloom (Q4→Q3→Q2), dann DOF (zusammen mit Q2), dann Partikelzahl (Q2→Q1→Q0) und erst ganz zuletzt Render-Skala. Die Bildrate wird nie gedrosselt, Simulationsschritte nie übersprungen (Grundlage §9.3d).

**Algorithmus:**

```ts
// called once per frame with the rAF interval
onFrame(dtMs) {
  win.push(dtMs);                                   // ring buffer, 60 frames
  if (win.length < 60) return;
  const missed = win.count(d => d > 1.5 * period) / 60;
  const p95 = win.percentile(95);
  const now = clock.now();
  const canStep = now - lastStepAt > 2000;
  if (canStep && (missed > 0.05 || p95 > 1.15 * period)) {
    stepDown(); lastStepAt = now; blockUpUntil = now + 10_000;
  } else if (canStep && now > blockUpUntil && !director.isMajorRunning()
             && p95 < 0.70 * period && sustainedFor(4000)) {
    stepUp(); lastStepAt = now;
  }
}
```

- Während grosser Sequenzen (Director-Kanal `major`) wird nie hochgestuft, aber sofort heruntergestuft.
- Partikel-Reduktion geschieht nicht schlagartig: Überzählige Partikel (über neuem `P_max`) werden zu Repräsentanten zusammengefasst und verblassen über 400 ms.
- Akku: Bei `navigator.getBattery()` nicht verfügbar in WKWebView → Rust meldet Energiequelle; auf Akku mit < 20 % startet der Regler auf Q3 und Ziel 60 Hz.
- Hintergrund: Fenster verdeckt/minimiert → Frame-Schleife stoppt vollständig (`visibilitychange`), Simulation pausiert; beim Zurückkehren springt nichts (Uhr wird angehalten, nicht nachgeholt).

---

## 2. Koordinaten und Kamera

### 2.1 Koordinatensystem

- **Welt:** rechtshändig, y nach oben, Einheiten = „Layout-Einheiten“. Jede Form liefert Ziele innerhalb einer Begrenzungskugel mit Radius 1 um den Ursprung (3D) bzw. eines Rechtecks innerhalb [−1,6; 1,6] × [−1; 1] (2D, an das Seitenverhältnis des Canvas angepasst). Ausnahme: Folders und Answers mit Achsen rechnen in einem Pixel-Raum (1 Einheit = 1 CSS-px) mit eigener orthografischer Kamera, damit Zeilenhöhen und Achsen pixelgenau sind; der Morph zwischen beiden Räumen läuft über eine Abbildung `px → world` zum Morph-Start (§3.6).
- **Bildschirm:** CSS-Pixel, Ursprung oben links; `dpr` nur für Render-Ziele.

### 2.2 Kamera-Modell

Eine einzige Kamera für alle Formen, beschrieben durch federnde Parameter:

```ts
interface CameraState {
  target: Vec3;       // look-at point
  distance: number;   // from target
  yaw: number;        // radians, around world y
  pitch: number;      // radians, clamp [-85°, 85°]
  fovY: number;       // radians; 2D uses ~1.2° (near-orthographic, §3.7)
  panPx: Vec2;        // screen-space offset (searchlight lean, quote framing)
}
```

Jeder Parameter hat eine eigene kritisch gedämpfte Feder (`k = 40`, `ζ = 1,0`, Einschwingen ≈ 0,63 s); Drehen mit Maus nutzt direkte Steuerung mit Trägheit (Reibung 4,0/s). Die Projektionsmatrix wird jedes Frame aus dem Zustand gebaut. Für 2D-Formen wird die Kamera mit `fovY = 1,2°` und kompensiertem Abstand `d = h / (2 · tan(fovY/2))` betrieben, sodass sie praktisch orthografisch abbildet (Restverzerrung < 0,5 px bei Formgrösse 1.600 px) und der Übergang zu 3D ohne Umschalten der Projektion gelingt (§3.7).

### 2.3 Steuerung

| Eingabe | 2D | 3D |
|---|---|---|
| Ziehen (links) | Verschieben | Drehen (yaw/pitch) |
| `Space` gedrückt + Ziehen | Drehen (kippt kurz in 3D-Vorschau, beim Loslassen zurück) | Drehen |
| Rechts-Ziehen / Zwei-Finger | Verschieben | Verschieben |
| Mausrad / Pinch | Zoom zum Cursor (Ziel wandert anteilig zum Cursor) | Zoom (Abstand) zum Cursor |
| `F` | Fokus: Begrenzungskugel der Auswahl füllt 60 % der kürzeren Canvas-Seite | dto. |
| `Esc` | Kamera-Verlauf zurück (Stapel mit 32 Zuständen), sonst Auswahl aufheben | dto. |
| Doppelklick leer | Kamera zurück auf „Home“ der Form | dto. |

Grenzen: Abstand `[0,15 · R; 6 · R]` (R = Formradius), Zoom 2D `[0,25×; 40×]`. Zoom-Schritt pro Rad-Raste ×1,12, Trackpad stufenlos.

### 2.4 Kamera-Automatik

- **Turning** (Lens-Panel → MOTION, Abschnitt §5.1.9): langsame Eigendrehung um die y-Achse, `ω = 0,035 rad/s × Speed%` (Speed 0–200 %, Standard 100 %). Hält an, solange der Mensch die Kamera bedient, und läuft 1,5 s nach der letzten Eingabe mit weicher Feder wieder an.
- **Suchlicht-Neigung** (Grundlage §9.3b): Fokussiert eine Suche oder die KI einen Cluster, wandert das Kameraziel um 18 % der Strecke zum Cluster-Zentrum, `panPx` so, dass der Cluster ins obere Drittel rückt (Platz für das grosse Zitat bleibt frei); Feder `k = 20`, `ζ = 1`.
- **Pfadflug** (Screensaver, Demo-Film): Catmull-Rom-Spline (zentripetal, α = 0,5) durch Kamerapositionen; Blickziel folgt einem zweiten Spline mit 0,8 s Vorlauf. Geschwindigkeit nach Bogenlänge konstant (Tabelle Bogenlänge → Parameter mit 256 Stützstellen).
- **Fokus beim Morph:** Jede Form liefert ihr „Home“ (Ziel, Abstand, Winkel). Beim Wechsel federt die Kamera parallel zum Morph auf das neue Home, ausser der Mensch hat in den letzten 3 s selbst navigiert (dann bleibt die Kamera, Ausnahme: 2D↔3D).

---

## 3. Morph-System

### 3.1 Grundidee

Jedes Partikel hat in jeder Form ein Ziel (oder ist dort „geparkt“, §3.2). Ein Morph tauscht `targetA ← aktuelle Ankerposition`, `targetB ← neues Ziel`, setzt `progress` von 0 auf 1 und lässt Feder, Strömungsfeld und Stagger den Rest erledigen. So entspricht der Morph der Grundlage §11.1 (Interpolation A → B mit `progress` und pro Punkt versetztem Delay) und zugleich §9.3d (Feder + Curl-Noise + Überschwingen).

### 3.2 Zuordnung Punkt → Ziel

1. **Identität vor allem:** Partikel `oid` bleibt immer dasselbe Objekt. Es gibt keine Neuverteilung von Partikeln auf andere Objekte (das würde Tooltips während des Morphs falsch machen).
2. **Teilnahme:** Eine Form bestimmt, welche Layer teilnehmen (Tabelle §5.0). Nicht teilnehmende Partikel werden **geparkt**: Ziel = Anker ihrer Gruppe in der neuen Form (oder Formzentrum), Alpha-Ziel 0, Grösse ×0,4. Sie verschwinden also nicht schlagartig, sondern fliessen in ihre Gruppe und verlöschen dort (200–400 ms). Beim Zurückmorphen erscheinen sie aus genau dem Anker.
3. **LOD-Wechsel:** Repräsentanten, die in beiden Formen Repräsentanten sind, morphen normal. Neue Repräsentanten erscheinen aus dem Anker ihrer alten Gruppe; wegfallende werden geparkt (§1.14).
4. **Gefilterte/versteckte** Partikel (Filter, Zeitfenster, Hide unsorted) behalten ihr Ziel, bekommen aber `HIDDEN`/`DIMMED` und verblassen; dadurch wirkt ein Filter wie ein Ausdünnen derselben Form, nicht wie ein neues Layout. Ausnahme: Answers, deren Layout vom Filter abhängt (Zählungen), rechnen neu und morphen.

### 3.3 Stagger („Choreografie statt Gleichzeitigkeit“)

Jeder Morph hat eine **Ursache**: Klickpunkt (Segment-Button → dessen Bildschirmposition auf den Canvas-Rand projiziert), Auswahl, Formzentrum (Tastatur), Quelle (Import). Pro Gruppe `g` (Cluster, Ordner, Säule …) wird die Bildschirmdistanz `d_g` ihres neuen Ankers zur Ursache bestimmt; Gruppen werden nach `d_g` sortiert:

```
Δ          = clamp(350 ms / G, 8 ms, 25 ms)       // G = number of groups; Grundlage: 8–25 ms
delayGroup = rank(g) * Δ                           // capped so that max ≤ 350 ms
delay_i    = delayGroup + jitter_i,  jitter_i = (hash01(oid) − 0.5) · 80 ms
delay_i    = clamp(delay_i, 0, 350 ms)
```

Bei nur einer Gruppe (z. B. Grid ohne Split) gilt `delay_i = 350 ms · (rank_i / N)^0.8` nach Distanz des Partikels zur Ursache (Bildschirm). `delay_i` wird beim Morph-Start in `meta.z` (f16) geschrieben (ein Upload pro Morph).

### 3.4 Ankerbahn und Strömungsfeld

Der Anker eines Partikels bewegt sich nicht linear und nicht über eine Bézier-Easing-Kurve, sondern folgt der Sprungantwort einer kritisch gedämpften Feder (physikalisch, Grundlage §9.3d):

```
τ_i     = max(0, t − delay_i)                      // local time
a(τ)    = 1 − (1 + ω τ) e^{−ω τ},   ω = 9.0 /s      // 90 % at ≈ 430 ms, 99 % at ≈ 740 ms
anchor  = mix(targetA, targetB, a(τ_i)) + lift_i · sin(π · a(τ_i))
lift_i  = 0.06 · normalize(curl(targetA·0.9 + seed_i))   // swarm bow, per particle
```

Das Partikel hängt an diesem Anker mit Feder-Preset `morph` (k 120, ζ 0,72) und erfährt zusätzlich das Strömungsfeld mit Hüllkurve:

```
env(τ) = sin(π · clamp(τ / 700 ms, 0, 1))^1.5       // flow strongest mid-flight
curlAmp_i = 0.42 · env(τ_i)                         // world units / s², §1.7
```

Folge: Punkte lösen sich gestaffelt, ziehen in geschwungenen Schwärmen (benachbarte Punkte haben ähnliches Curl-Feld → sie fliegen gemeinsam), werden durch die Feder leicht überschwingend eingerastet (≈ 4 %).

### 3.5 Zeitachse eines Morphs (`--dur-morph` = 1200 ms)

| t [ms] | Geschehen |
|---|---|
| 0 | Director startet Sequenz `morph` (Kanal `major`, §8). Labels der alten Form blenden aus (120 ms). Die Klartext-Frage scrambelt zur neuen Frage (§9.15). Glitch-Bänder, falls Wechsel zwischen „grossen Ansichten“ (§9.19). |
| 0–350 | Gruppen lösen sich gestaffelt von der Ursache aus. |
| 0–250 | Optional Glitch (nur Form ↔ Antwort oder Antwort-Familie wechselt). |
| 300–750 | Höhepunkt des Strömungsfelds; Velocity-Stretch sichtbar (Sprites bis 6× gestreckt). |
| 450–650 | Chromatischer Versatz: `chroma(t) = 2 px · sin(π · (t−450)/200)` (Calm 0, Off 0). |
| 700–1100 | Anker erreichen > 95 %; Feder rastet mit Überschwingen ein. |
| 900 | Achsen/Gitter/Ringe der neuen Form zeichnen sich (Linien wachsen 300 ms). |
| 1050 | Labels der neuen Form blenden ein (gestaffelt 14 ms nach Priorität). |
| 1200 | Morph gilt als beendet, wenn 98 % der Partikel < 0,5 px vom Ziel und mittlere Geschwindigkeit < 2 px/s; sonst spätestens 1.600 ms (harte Grenze). Director meldet `morph.done`. |

Der Klartext-Satz (Antwort) erscheint mit rollenden Zahlen ab 900 ms (§7).

### 3.6 Unterbrechen und Umlenken

- **Neuer Morph während eines Morphs** (Mensch klickt schnell weiter): kein Abbruch, sondern **Umlenken**: `targetA ← aktueller Anker` (auf der GPU in einem Kopier-Pass `anchorNow → targetA`), `targetB ← neues Ziel`, `progress` neu, Geschwindigkeiten bleiben erhalten → keine Sprünge, keine Richtungsknicke.
- **Esc während Morph:** Umlenken zurück zur Ausgangsform (wie Undo, aber ohne Rückwärts-Rauschen).
- **Pixel-Raum ↔ Welt-Raum:** Beim Morph zwischen einer Welt-Form (Anatomy) und einer Pixel-Form (Folders) werden die Pixelziele zum Morph-Start über die inverse Kamera der Zielform in Welt-Koordinaten auf der Ebene z = 0 übersetzt; während des Morphs blendet die Kamera auf die Zielkamera (gleiche 1.200 ms, Feder). Nach `morph.done` wird intern auf die Pixel-Kamera umgeschaltet (unsichtbar, < 0,5 px Abweichung, Test §13).
- **Daten ändern sich während eines Morphs** (Import): neue Ziele werden erst nach `morph.done` übernommen; neue Partikel erscheinen dann mit Ankunfts-Blitz.

### 3.7 2D ↔ 3D

Formen mit beiden Varianten: Anatomy (3D nativ; 2D = Seitenansicht flach), Clusters, Spheres/Bubbles, Shells, Grid (3D = Würfel), Wheel (3D = Spirale), Ribbon (3D nativ; 2D = Draufsicht x/y), Folders (3D = geneigte Terrasse). Answers sind 2D; ein 3D-Druck auf einer Antwort kippt sie nur leicht (12°) als Vorschau und federt zurück, ausser die Antwort hat eine 3D-Variante (Strata, Ribbon).

Mathematik: Das 3D-Layout liefert `z`; das 2D-Layout ist dasselbe mit `z · λ`, `λ ∈ [0,1]`. Zusätzlich wechselt die Kamera:

```
fovY(u)     = mix(1.2°, 35°, u)
distance(u) = h_frame / (2 · tan(fovY(u)/2))      // dolly compensation: frame height constant
pitch(u)    = mix(0°, −28°, u)                    // "flat view tilts back"
yaw(u)      = mix(0°, 18°, u)
λ_i(u)      = clamp((u − d_i) / 0.6, 0, 1),  d_i = 0.4 · depthRank_i   // front rows gain depth first
aperture(u) = 0.6 · smoothstep(0.3, 1.0, u)
```

`u` folgt selbst einer kritisch gedämpften Feder (ω = 6/s). Das ergibt den „Vertigo“-Eindruck: Die flache Ansicht kippt nach hinten weg, gewinnt Tiefe, und die Tiefenunschärfe setzt ein (Grundlage §9.3d). Rückweg: Blende zuerst auf 0 (0–250 ms), dann `u → 0`.

| t [ms] | 2D → 3D | 3D → 2D |
|---|---|---|
| 0 | `u` startet; 3D-Ziel aus Cache (sonst Worker, ≤ 40 ms, Kamera wartet) | Blende → 0 |
| 0–700 | Kippen, fov wächst, Abstand fährt mit | — |
| 200–1100 | Tiefe wächst gestaffelt (vorne zuerst) | 250–1150: Tiefe schrumpft (hinten zuerst), Kamera kippt nach vorn |
| 300–1400 | DOF blendet ein | — |
| 1400 | Ende, Labels neu platziert | 1400: fov 1,2°, Ende |

Calm: 700 ms, kein DOF-Einblenden (DOF erst am Ende in 200 ms), kein Gestaffel. Off: Überblendung 240 ms zwischen gerendertem 2D- und 3D-Bild (zwei Frames werden für die Dauer der Überblendung beide gerendert).

---

## 4. ARRANGEMENT: Anatomy ↔ lens

### 4.1 Bedeutung

Der Slider (Grundlage §9.3 B) mischt stufenlos zwei Positionen jedes Punkts: links **Anatomy** (echte Struktur: Ordner, Zeit, Quelle), rechts **lens** (KI-Sicht: Bedeutung, Embedding-Nähe). In einer der Referenzen heisst dasselbe Bedienelement „Anatomy ↔ Layout“; die Beschriftung bleibt nach Grundlage und 08 **Anatomy** · **lens**, der Tooltip erklärt „From real structure to meaning“. Bei FORM = Anatomy ist die rechte Seite die reine Bedeutungswolke. Bei anderen Formen bestimmt der Slider die **Ordnung innerhalb der Form**: links nach Struktur (Ordner, Zeit, Quelle), rechts nach Bedeutung (Embedding-Reihenfolge), Zwischenwerte mischen die beiden Positionen der Form. Bei Answers ist der Slider deaktiviert (ausgegraut, Tooltip „Answers keep their structure“), weil Antworten Zahlen exakt abbilden müssen.

Darunter `Order` (Oldest first / Newest / Size) bestimmt die Reihenfolge der Struktur-Seite (Grid, Folders, Rückenmark).

### 4.2 Die lens-Koordinaten

- Quelle: Embeddings (Chunks → Mittelwert pro Record; Notes/Lessons eigene Embeddings), siehe 05.
- **UMAP 3D** in `lens.worker` mit `umap-js`: `nNeighbors = 15`, `minDist = 0,08`, `spread = 1,0`, `nEpochs = 200`, Saat fest (`0xC0C7E`). UMAP läuft auf einer Stichprobe von höchstens 30.000 Objekten (alle Notes/Lessons/Entities + geschichtete Record-Stichprobe). Dauer M1: 20–40 s, als Hintergrund-Job mit Fortschritt im Status („lens 62 %“).
- **Übrige Objekte:** Out-of-sample-Platzierung über die k = 8 nächsten Stichproben-Nachbarn im Embedding-Raum (kNN-Abfrage über sqlite-vec im Backend), gewichtet `w = 1/(d + 1e-3)`, plus Zitter 0,01. Neue Objekte (Import) werden genauso eingeordnet, ohne UMAP neu zu rechnen; bei > 10 % neuen Objekten rechnet die Konsolidierung (Schlaf) UMAP neu.
- **Bis UMAP fertig ist:** PCA-3D über eine Stichprobe von 5.000 (randomisierte PCA, < 200 ms), Slider-Ende zeigt in Mono „lens · approximate“.
- **Ohne Embeddings** (< 20 % eingebettet): Slider deaktiviert, Hinweis „lens needs embeddings · 1,204 / 9,880“. Nicht eingebettete Objekte liegen in lens auf einem schwachen „Warte-Ring“ (Radius 1,15, Alpha 0,3).
- **Normierung und Ausrichtung:** Die lens-Wolke wird per **Procrustes** (Rotation + gleichförmige Skalierung + Verschiebung, SVD auf 3×3-Kovarianz) auf die Anatomy-Positionen derselben Objekte ausgerichtet. Dadurch minimiert sich die Summe der Wege, und das Hinüberblenden wirkt wie ein Umordnen statt wie eine Explosion. Danach Skalierung auf Begrenzungskugel 1,0.
- **Clusterung für lens und Clusters:** HDBSCAN-ähnlich ist zu teuer; verwendet wird k-Means++ auf den lens-Koordinaten mit `k = clamp(round(√(N/40)), 6, 48)`, danach Zusammenlegen von Clustern < 0,4 % (Fold). Cluster-Namen kommen aus 05 (Themen-Labels) oder in No-AI-Modus aus den häufigsten Schlagwörtern (TF-IDF, 2 Wörter).

### 4.3 Mischformel

Pro Partikel mit Slider-Wert `s ∈ [0,1]` (Uniform, live beim Ziehen):

```
d_i  = clamp(|anatomy_i − center_anatomy| / R, 0, 1)      // distance from brain centre, normalised
s_i  = smoothstep(0, 1, clamp((s − 0.25 · (1 − d_i)) / 0.75, 0, 1))   // outer points leave first
base = mix(anatomy_i, lens_i, s_i)
bulge = 0.08 · sin(π · s_i) · normalize(curl(anatomy_i · 1.1 + seed_i))
anchor = base + bulge
```

- Die Mischung ist eine reine Funktion von `s` (keine Zeit): Hin- und Herziehen ist exakt umkehrbar; die Partikel folgen dem Anker mit Feder `morph`, darum wirkt es trotzdem physisch.
- Der „Bulge“ lässt Zwischenzustände wie aufatmenden Nebel aussehen statt wie gerade Linien.
- Farbe: Bei `Colour = Space` bleibt die Farbe gleich; bei `Colour = None` wechselt sie nicht. Labels: unter `s < 0,5` Regionen-Labels (Anatomy), darüber Themen-Labels (lens), überblendet zwischen 0,4 und 0,6.
- Klick auf die Slider-Enden animiert `s` mit Feder (k 60, ζ 0,9), also ca. 0,6 s.
- Tastatur: `[` und `]` verschieben `s` um 0,1.
- Bei anderen Formen gilt dieselbe Formel mit `anatomy_i := structPos_i` und `lens_i := meaningPos_i` der jeweiligen Form (beide vom Layout-Worker in einem Durchgang geliefert; `targetB` und `targetL`).

---

## 5. Formen (FORM)

### 5.0 Gemeinsame Regeln

Jede Form ist beschrieben durch: **Daten-Mapping** (welche Objekte, welche Felder), **Layout-Formel**, **Achsen/Labels**, **Interaktion**, **Klartext** (Frage + Antwort-Template, Rechenregel §7), **Grenzfälle** (0, 1, 1 Mio Punkte).

Teilnahme der Layer (✓ = Partikel sichtbar, P = geparkt):

| Form | Records | Conversations | Facts | Notes | Lessons/Pref./Dec. | Entities (Hubs) | Directions/Dead Ends |
|---|---|---|---|---|---|---|---|
| Anatomy | ✓ (Stamm, Mark, Äste) | ✓ nur als Proto-Krone (§5.1.6) | ✓ Krone innen | ✓ Krone | ✓ Kern | ✓ Krone aussen | ✓ Krone |
| Grid, Ribbon, Wheel, Folders | ✓ | P | P | P | P | P | P |
| Spheres/Bubbles, Clusters | ✓ | P | ✓ | ✓ | ✓ | ✓ | ✓ |
| Shells | ✓ | P | ✓ | ✓ | ✓ | P | ✓ |
| Answers | je Antwort (§6), Standard nur Records | | | | | | |

Gemeinsame Grenzfälle:
- **0 Objekte:** Ein einzelner, langsam atmender Punkt (`--text-3`) in der Mitte, darüber der Leerzustands-Text aus 08 (z. B. „Nothing here yet. Bring something in.“); Klartext-Antwort „No entries yet.“. Kein Achsengerüst ohne Daten.
- **1 Objekt:** Partikel in der Mitte der Form, Grösse ×2, Label sichtbar; alle Bereichsberechnungen mit Spannweite 0 werden auf ein Fenster von ±12 h (Zeit) bzw. ±0,5 (Index) gesetzt, keine Division durch 0.
- **1 Mio Objekte:** LOD nach §1.14; Layout-Rechnung über Gruppen + Repräsentanten; Legende „1 dot ≈ w entries“.

WHAT SHOWS (Grundlage §9.3 B) gilt für alle Formen: **Colour** (None, Space, Kind, Speaker, Age) setzt den Paletten-Index; **Size** (Entries, Links, Hub score) das Grössen-Attribut; **Filter** dimmt; **Split** teilt die Form in nebeneinanderliegende Teilformen (max. 12; Rest „Other“); **Hide unsorted** parkt Unsorted. MERGE AND FOLD fasst Gruppen unter einer Schwelle (Standard 1,5 %) zu „Other (n)“ zusammen oder behält nur die Top-k (Standard 12). Toggles: **Counts** zeigt Zahlen an Gruppen/Marken; **Links** zeichnet Link-Linien (§1.10); **Scatter** an = Partikel füllen die Fläche einer Marke, aus = Partikel ziehen sich auf Mittellinien/Konturen zusammen (schärferes Diagramm).

### 5.1 Anatomy (Brain) – das Erkennungszeichen

Die ganze Akte als **klar erkennbares Gehirn aus Partikeln**, seitlich gesehen (sagittal, Stirn links), frei drehbar: Grosshirn mit Windungs-Anmutung, Kleinhirn, Hirnstamm, ein **langes Rückenmark**, von dem sich **feine Nervenäste** nach aussen verzweigen, unten bis zu einem ganzen Nervensystem in Körperform (Schultern, Arme, Rumpf als feine Nervenbäume aus Punkten). Der Gesamteindruck ist der einer leuchtenden Qualle oder eines Neurons (Grundlage §9.3b): oben eine dichte, leuchtende Krone (Notes und abgeleitetes Wissen), darunter ein langer, sich verjüngender, leicht geschwungener Strang aus hellen Punkten (die Originale), der sanft pendelt.

#### 5.1.1 Gehirn-Mesh erzeugen (einmalig, deterministisch, eigenes Modell)

Kein fremdes Asset: Das Mesh entsteht prozedural aus einer Signed Distance Function (SDF) in `anatomy.worker`, Generator-Version im Cache-Schlüssel. Achsen: x = anterior (Stirn, −) → posterior (+), y = superior, z = lateral; Längeneinheit so, dass das Grosshirn in x die Länge 2,0 hat.

```
// smooth union / subtraction (polynomial, k = blend radius)
smin(a,b,k), smax(a,b,k)
cerebrumHemi(p, side) =
   smin( ellipsoid(p - (0.00, 0.10, side·0.36), (1.00, 0.70, 0.40)),     // main mass
   smin( ellipsoid(p - (-0.55, 0.05, side·0.34), (0.50, 0.55, 0.36)),    // frontal lobe
   smin( ellipsoid(p - (0.62, 0.00, side·0.33), (0.45, 0.52, 0.34)),     // occipital lobe
         ellipsoid(p - (0.05, -0.38, side·0.38), (0.62, 0.30, 0.30)),    // temporal lobe
         0.18), 0.20), 0.22)
cerebrum(p)  = smax( min(cerebrumHemi(p,+1), cerebrumHemi(p,-1)),
                     -slab(p.z, 0.018), 0.02 )                          // longitudinal fissure
gyri(p)      = 0.035 · ridged(p · 5.5) + 0.012 · ridged(p · 13.0)       // sulci/gyri relief
sylvian(p)   = 0.05 · groove(p, plane(-0.15, -0.12, tilt 25°))          // lateral sulcus
cerebellum(p)= ellipsoid(p - (0.78, -0.52, 0), (0.42, 0.26, 0.55)) + 0.010 · sin(p.y · 90.0)  // folia
brainstem(p) = capsuleCurve(p, [(0.30,-0.30,0), (0.42,-0.70,0), (0.46,-1.05,0)], r 0.15 → 0.11)
brain(p)     = smin( smin(cerebrum(p) - gyri(p) + sylvian(p), cerebellum(p), 0.05), brainstem(p), 0.08 )
```

`ridged(x) = 1 − |simplex(x)|` (2 Oktaven) erzeugt gewundene Grate. Das Mesh wird per Marching Cubes auf einem 128³-Gitter (Begrenzungsbox [−1,2; 1,2] × [−1,2; 0,9] × [−0,9; 0,9]) erzeugt, ≈ 80–120k Dreiecke, Dauer 1,5–3 s im Worker, danach als `Float32Array` (Positionen, Normalen) in `viz_cache` gecacht. Das Mesh wird nicht als Fläche gerendert; es dient (a) dem Poisson-Sampling und (b) der **Brain outline** (§5.1.9).

#### 5.1.2 Poisson-Sampling der Krone

Die Krone ist die **graue Rinde**: ein Volumenband zwischen Oberfläche und Tiefe 0,12 unter der Oberfläche (`−0,12 ≤ sdf ≤ 0`), Kleinhirn eingeschlossen. Verfahren **Weighted Sample Elimination** (Yuksel 2015), weil es exakt `M` Punkte mit Blue-Noise-Verteilung liefert:

1. `5M` Kandidaten gleichverteilt im Band (Rejection-Sampling in der Box, SDF-Test).
2. Zielradius `r_max = 2 · ∛(V_band / (4√2 · M))`; Gewicht jedes Kandidaten `w = Σ (1 − d/(2 r_max))^8` über Nachbarn im kd-Baum.
3. Wiederholt den Kandidaten mit höchstem Gewicht entfernen (Heap), Nachbargewichte aktualisieren, bis `M` übrig.

`M` = Anzahl der Kronen-Objekte + 15 % Reserve-Slots (für neue Notes ohne Neuberechnung, §5.1.4). Dauer M1: 20k Punkte ≈ 180 ms, 100k ≈ 1,1 s (gecacht pro `M`-Stufe, Stufen ×1,5).

Schichtung innerhalb der Krone nach Tiefe (sdf-Wert): aussen (−0,03 … 0) Entities/Hubs und Notes, mittig (−0,08 … −0,03) Notes, innen (−0,12 … −0,08) Facts. **Lessons, Preferences, Decisions** liegen im tiefen Kern (Bereich um den Thalamus/Hippocampus, Ellipsoid um (0,15; −0,10; ±0,18), Radien (0,25; 0,14; 0,10)) – die Regeln liegen sichtbar im Innersten; Lessons pulsieren in `lesson`. Directions liegen an der Stirn (Frontallappen-Rand, hell), Dead Ends im Hinterhauptbereich (gedämpft) – nur als Region-Präferenz innerhalb ihres Ordners, nicht als eigene Region.

#### 5.1.3 Regionen: Ordner/Themen auf der Rinde

Jeder Ordner (Grundlage §5.9b; ohne Ordner: Space) bekommt eine zusammenhängende Region. Zuordnung exakt kapazitätstreu:

1. Ordner-Zentroiden im Embedding-Raum → 1D-Ordnung per PCA (PC1) bzw. ohne Embeddings nach Space und Name. Benachbarte Themen werden so benachbarte Regionen.
2. Alle Rinden-Proben nach ihrem Winkel `α = atan2(y − 0,05, x)` um die Gehirnmitte in der Sagittalebene sortieren (Stirn → Scheitel → Hinterkopf → Schläfe), getrennt pro Hemisphäre (z-Vorzeichen); die rechte Hemisphäre folgt der linken in umgekehrter Richtung, sodass die Abfolge geschlossen ist.
3. Jeder Ordner bekommt einen zusammenhängenden Abschnitt der sortierten Liste mit genau `n_folder` Proben (Kapazität exakt).
4. Innerhalb der Region: Notes nach ihren lens-Koordinaten (PC1/PC2 der Region) in Streifen sortiert (Rang-Abgleich: Proben in `√n` Streifen nach α, darin nach Tiefe/z; Notes analog nach PC1 dann PC2) → ähnliche Notes liegen nah beieinander (Grundlage §11.2).

Farben: Region = Ordnerfarbe aus der aktiven Palette. Bei **Violet Nebula** violett-magenta dominierte Krone; bei **Lava** ist die Krone mehrfarbig – Gelb, Orange, Rot, Pink, Türkis, Violett nach Region; bei **Ocean** blau/türkis leuchtend. Das Rückenmark bleibt in allen Paletten hell/weisslich (`--text` mit α 0,75) mit farbigen Einsprengseln: Ein Record bekommt die Farbe seines Space nur, wenn er in einer Note zitiert wird (Provenance); alle anderen bleiben weiss. So zeigt das Mark, welche Originale Wissen geworden sind.

#### 5.1.4 Hirnstamm, Rückenmark, Nervenäste: die Originale

Die **Records** (Originale) bilden Hirnstamm, Rückenmark und die Nervenäste.

**Mittellinie:** zentripetale Catmull-Rom-Kurve `C(u)`, `u ∈ [0,1]`, durch 8 Kontrollpunkte (Gehirnmitte unten → Hirnstamm → langer Strang nach unten mit leichter S-Kurve): `(0,40; −0,55; 0) (0,45; −1,05; 0) (0,42; −1,6; 0) (0,36; −2,2; 0) (0,38; −2,8; 0) (0,44; −3,4; 0) (0,40; −4,0; 0) (0,34; −4,6; 0)`. Das Rückenmark ist damit etwa 2× so lang wie das Gehirn hoch ist („langer Strang“); die Kamera-Home-Position zeigt Krone und den oberen Teil des Marks, der Rest läuft unten aus dem Bild bzw. wird beim Herauszoomen sichtbar.

**Radius:** `r(u) = 0,13 · (1 − 0,75 u)^1.2 + 0,012` (verjüngend).

**Platzierung eines Records:** Parameter `u` nach Zeit (Order: Oldest first = älteste unten an der Spitze, neueste oben am Hirnstamm, d. h. die Zeit fliesst ins Gehirn; Newest = umgekehrt; Size = nach Tokens). Querschnitt: Winkel `θ = 2π · hash01(oid)`, Radius `ρ = r(u) · √hash01'(oid)` (gleichmässig in der Scheibe). Das Ziel ist **prozedural** (Flag `PROCEDURAL`): `targetB.xyz = (u, ρ, θ)`; der Shader berechnet `C(u) + Frame(u) · (ρ cos θ, ρ sin θ)` mit Rotation-Minimizing-Frame. Dadurch kann das Mark pendeln, ohne dass die CPU Ziele neu schreibt.

**Nervenäste:** Vom Rückenmark zweigen Äste nach aussen ab, die sich weiter verzweigen und zu den Rändern auslaufen (dünne Partikelketten). Struktur:

- **Ein Ast pro Quelle** (Claude Code, Claude.ai, ChatGPT, Gemini, Markdown/Obsidian, PDF, Messenger, Sprachmemos, Proxy, Schnellerfassung …), angeordnet links/rechts abwechselnd entlang des Marks. Punkte entlang der Äste = Originale **nach Quelle**: Ein Record liegt im Stamm, wenn er zu den jüngsten 35 % gehört oder seine Quelle weniger als 2 % ausmacht; sonst in seinem Quellen-Ast. So bleibt der Stamm dicht, und die Äste zeigen, woher das Gedächtnis kommt.
- **Körperform:** Die Abzweigpunkte und Richtungen folgen einer stilisierten menschlichen Nervensystem-Silhouette: oberes Drittel → **Schultern und Arme** (zwei Hauptäste je Seite, nach aussen und dann nach unten, Armlänge 2,2), mittleres Drittel → **Rumpf** (Interkostal-Äste, kurz, waagrecht, 0,6–0,9 lang), unteres Ende → **Becken und Beine** (zwei lange Äste nach unten, Länge 2,6). Es gibt **kein** Körper-Mesh, nur die Äste; die Form entsteht allein aus den Punktketten.
- **Verzweigung:** jeder Hauptast ist ein L-System-artiger Baum, deterministisch aus Saat (Quelle-ID): Tiefe 4, an jedem Knoten 2 Kinder mit Winkel ±(22° … 38°), Längenfaktor 0,68, Radius 0,02 → 0,004. Die Kapazität eines Asts (Anzahl Punkte) ist proportional zur Anzahl Records der Quelle; Punkte verteilen sich entlang der Kanten nach Kantenlänge × Tiefen-Gewicht (Stamm dichter als Spitzen), mit Querstreuung ≤ Radius. Am äussersten Ende werden die Ketten lückenhaft (Punktabstand × 1,6) und laufen aus.
- **Zeit entlang der Äste:** Innerhalb eines Asts liegen ältere Records weiter aussen (an den Spitzen), neuere näher am Mark.
- Ast-Ziele sind ebenfalls prozedural: `(branchId, segmentU, offset)`; die Ast-Geometrie (≤ 4.096 Segmente) liegt in einer kleinen Textur und pendelt mit dem Mark mit.

**Reserve-Slots:** Krone und Äste halten 15 % freie Plätze. Neue Objekte (Import, neue Note) bekommen den nächsten freien Slot ihrer Region/ihres Asts (nächster freier Slot nach Ordnung); erst wenn eine Region > 100 % belegt, wird die Anatomy neu berechnet und gemorpht (höchstens alle 60 s, nie während einer grossen Sequenz).

#### 5.1.5 Bewegung: Qualle und Neuron

- **Atmen der Krone:** Skalierung um das Kronenzentrum `1 + 0,01 · sin(2π t / 6 s)` (±1 %, 6 s Periode, Grundlage §9.3b). Calm ±0,5 %, Off 0.
- **Pendeln des Marks:** Die Kontrollpunkte `P_k` (k = 2…7) drehen sich um die Achse durch `P_1` (Hirnstamm) mit gedämpft-getriebenem Pendel: `φ_k(t) = A_k · sin(2π t / 7,5 s − 0,35 · k) + 0,3 A_k · noise(t · 0,1 + k)`, `A_k = 2,5° + (k−2) · 0,7°` (oben 2,5°, Spitze 6°). Die Phasenverschiebung lässt eine Welle nach unten laufen wie ein Quallententakel. Äste hängen an ihren Abzweigpunkten und erben die Rotation, plus eigenes Nachschwingen (Feder k 12, ζ 0,3 im Shader auf den Ast-Winkel). Calm: Amplituden ×0,4. Off: still.
- **Turning:** Eigendrehung nach §2.4 (Standard an in Anatomy, sonst aus).
- **Ruhe-Leben:** Curl-Noise nach §1.7, Funkeln nach §1.9.

#### 5.1.6 Proto-Krone vor dem Ordnen

Solange es noch keine Notes gibt (No-AI-Modus am Anfang, oder vor dem ersten Gedächtnis-Lauf), besteht die Krone aus **Conversations** (ein Punkt pro Gespräch, Layer 10), nach Source/Projekt in Regionen gelegt. Entsteht eine Note, wird sie aus den Punkten ihrer Quell-Conversations „geknospt“: neuer Punkt erscheint am Schwerpunkt dieser Punkte mit Ankunfts-Blitz, die Conversation-Punkte verblassen über 2 s, sobald sie vollständig durch Notes abgedeckt sind. Damit zeigt die Krone nie erfundene Daten.

#### 5.1.7 Links und Hubs in Anatomy

- Links (Toggle) zeigen `derived_from` von Notes zu ihren Records als feine Faserbahnen von der Krone durch den Hirnstamm ins Mark und in die Äste (max. 20k, Deckkraft 0,04–0,12). Das wirkt wie Nervenbahnen und ist echt (Provenance).
- **Hub-Variante (Edge-Bundling):** Bei `Then by = Hub` und Links an bündeln sich viele farbige Linien zu Hub-Punkten: Kanten zwischen Objekten und ihren Hubs werden mit **hierarchischem Bundling** gezeichnet (Kontrollpunkte entlang des Pfads Objekt → Cluster-Zentrum → Hub, Bündelungsstärke β = 0,85, Holten 2006). Hubs werden ×2,5 grösser und leicht heller; Punkte ohne Hub-Bezug schweben frei im Raum. Diese Variante ist auch in lens (`s = 1`) verfügbar; dort entsteht das Bild „farbige Linien laufen zu einem Hub zusammen, einzelne Punkte schweben frei“.

#### 5.1.8 Labels, Interaktion, Inset-Charts

- Boxed Labels: Regionen (Ordnernamen) an der Aussenkante der Region, Hubs (Top 8 nach Zoom), Quellen-Äste mit Mono-Kürzel an der Astwurzel („CLAUDE CODE 23,076“).
- Hover: Tooltip mit Hover-Pfad (§1.11); Klick: Auswahl, Detail-Spalte, Schockwelle (§9.5).
- Doppelklick auf Region: Kamera fokussiert die Region, andere Regionen dimmen auf 35 %.
- **Inset-Charts mit Linked Highlighting:** Im Anatomy-Modus kann unten im Canvas ein schmaler Streifen mit kleinen Zeit-Diagrammen eingeblendet werden (lens-Panel → Anatomy → „Charts“: z. B. „EACH MONTH BY SPEAKER“ als gestapelte Monatssäulen, „LABELS OVER TIME“ als Ridgeline der häufigsten Labels; Titel in Versalien nach 08). Brushing (Ziehen) über ein Inset-Diagramm setzt einen Auswahlbereich (Zeitraum × Kategorie); die zugehörigen Punkte im 3D-Gehirn leuchten auf (`highlight`-Textur, Welle wie bei der Suche, §9.9), alle anderen dimmen auf 25 %. Umgekehrt: Auswahl im Gehirn hebt die Anteile in den Inset-Diagrammen hervor (weisse Überlagerung der Balkenanteile). Antwortzeit Brush → Gehirn ≤ 16 ms (Bitset aus dem Store).

#### 5.1.9 Anatomy-Optionen im lens-Panel

Eigene Abschnitte im lens-Panel (Gestaltung nach 08), nur bei FORM = Anatomy sichtbar:

| Abschnitt | Option | Werte | Wirkung |
|---|---|---|---|
| DRAWN | Links | an/aus | wie Toggle Links, nur für Anatomy gemerkt |
| DRAWN | Brain outline | 0–100 %, Standard 12 % | Deckkraft der Gehirn-Kontur: Silhouettenlinien des Meshes (Kanten mit Normale ⟂ Blickrichtung, im Shader per `|n·v| < 0,18` aus einem dünnen Mesh-Render in eine separate Linienebene, 1 px, Farbe `--text`), plus sehr schwache Füllung 0,02 × Deckkraft |
| DRAWN | Point size | 25–300 %, Standard 100 % | multipliziert alle Punktgrössen dieser Form |
| MOTION | Turning | an/aus | Eigendrehung §2.4 |
| MOTION | Speed | 0–200 %, Standard 100 % | Drehgeschwindigkeit und Pendel-/Atem-Tempo (nicht die Morph-Dauer) |

#### 5.1.10 Klartext und Grenzfälle

- Frage: „What is in my head right now?“
- Antwort: „{notes} notes grown from {records} originals. The largest region is {region}, {regionCount} entries.“ Rechenregel: `notes` = sichtbare Notes, `records` = sichtbare Records, `region` = Ordner mit den meisten Kronen-Objekten (Gleichstand: zuletzt aktiv). Ohne Notes: „{records} originals from {sources} sources. Notes will grow as CORTEX reads them.“
- 0: Grenzfall allgemein, aber als Keim: ein einzelner Punkt an der Hirnstamm-Position. 1: Ein Punkt im Hirnstamm, Gehirn-Kontur (Brain outline) mit 12 % sichtbar, damit die Form erkennbar bleibt. 1 Mio: Krone hat selten mehr als 50k Objekte und bleibt voll; Records im Mark/Ästen werden repräsentativ (Gruppen = Quelle × Monat), Mark-Dichte bleibt visuell gleich, Legende „1 dot ≈ w entries“ nur für das Mark.

### 5.2 Grid

- **Mapping:** Records (Standard) in Reihenfolge `Order`; mit ARRANGEMENT rechts nach lens-Reihenfolge (Hilbert-Kurven-Index der 2D-lens-Koordinaten, damit Ähnliches benachbart ist). Farbe nach Colour.
- **Layout:** Seitenverhältnis `a = W/H` der Canvas-Fläche ohne Ränder (48 px). `cols = ceil(√(N·a))`, `rows = ceil(N/cols)`, Abstand `s = min(W/cols, H/rows)`, Position `(i mod cols, ⌊i/cols⌋) · s` zentriert. Bei Split: eine Teilfläche pro Gruppe, Flächen nach Anzahl via Treemap-Streifen (squarified) und darin dasselbe Grid. 3D: Würfel mit Kante `⌈∛N⌉`, Reihenfolge Zeile → Spalte → Ebene.
- **Achsen/Labels:** keine Achsen; bei Split Boxed Label je Teilfläche oben links mit Count.
- **Interaktion:** Hover/Klick; Bereich ziehen = Auswahl.
- **Klartext:** „What do I have, in order?“ → „{n} entries, from {oldest} to {newest}.“ (Datumsformat „4 Jun 2026“).
- **Grenzfälle:** 1 Mio: Grid bleibt exakt (Repräsentanten in Grid-Reihenfolge, jede Zelle repräsentiert `w` aufeinanderfolgende Einträge), Legende.

### 5.3 Ribbon

- **Mapping:** Records; x = Zeit, y = Space, z = Embedding-Nähe (Grundlage §11.2).
- **Layout:** `x = −1,6 + 3,2 · (t − t_min)/(t_max − t_min)`; Space-Bänder: `y_center(space) = 0,8 − 1,6 · (k + 0,5)/K`, Streuung in y gauss mit `σ = 0,25 · Bandhöhe`; `z = 0,35 · lensPC1_i` (1D-Projektion der lens-Koordinaten). Dichtezonen: 2D-Histogramm 256 × 64 (x × Band) mit Gauss-Glättung σ = 1,5 Zellen; Helligkeitsbonus `1 + 0,8 · (density/density_max)^0,7` → dichte Zonen leuchten (in violett bei Violet Nebula). Ältere Zeitbereiche nicht gedimmt.
- **Partikel-Band-Einlauf** beim Laden (Grundlage §9.3b, §9.17): von links nach rechts.
- **Achsen:** Zeitachse unten (Monatsticks, Versal-Labels), Space-Namen links als Boxed Labels.
- **Interaktion:** Ziehen in 3D dreht das Band; Brush auf der Zeitachse setzt Zeitraum für alle Ansichten.
- **Klartext:** „How did my spaces move through time?“ → „{space} leads in {month}; the densest week was {week}, {count} entries.“ Regel: Space mit Maximum im letzten vollständigen Monat; dichteste ISO-Woche über alle.
- **Grenzfälle:** Spannweite < 1 Tag → x nach Stunde; 1 Mio → Repräsentanten je (Woche × Space).

### 5.4 Wheel

- **Mapping:** Records; Sektoren nach Space, radial nach Zeit (Grundlage §11.2).
- **Layout:** Sektorwinkel `Δθ_g = (2π − G · pad) · n_g / N`, `pad = 0,02 rad`, Start bei 12 Uhr, im Uhrzeigersinn, Spaces nach `spaces.sort`. Radius `r = 0,25 + 0,7 · (t − t_min)/(t_max − t_min)` (älteste innen), Winkel im Sektor nach R2-Folge `θ = θ_g + Δθ_g · frac(0,5 + i · 0,7548776662)`. 3D: Spirale `z = 0,6 · (r − 0,25)` (Zeit hebt sich).
- **Labels:** Space-Name aussen am Sektor (Boxed, mit Count bei Counts), Jahresringe als dünne Kreise `--line`.
- **Klartext:** „How is each space spread over time?“ → „{space} is the oldest area, since {date}; {space2} is the newest, since {date2}.“
- **Grenzfälle:** 1 Space → Vollkreis; Watermark hinter dem Rad (§9.18).

### 5.5 Spheres (mit Variante Bubbles)

- **Mapping:** Gruppen nach `Clusters by` (Standard Space); alle Layer mit ✓ (Tabelle §5.0).
- **Layout Spheres:** Gruppenradius `R_g = 0,08 + 0,42 · ∛(n_g / n_max)`; Zentren: `d3.packSiblings` auf `R_g · 1,15` in der Ebene, dann z = 0 und leichte Tiefenstaffelung `z = 0,2 · sin(2,4 · rank)`. Oberfläche per Fibonacci: `y = 1 − 2(i+0,5)/n`, `ρ = √(1 − y²)`, `φ = i · π(3 − √5)`, Punkt `c_g + R_g (ρ cos φ, y, ρ sin φ) + 0,03 R_g · noise`. Jede Kugel dreht sich langsam (0,02 rad/s, Richtung aus Saat) – „frei drehbar“ zusätzlich über die Kamera.
- **Nebel-Darstellung (Theme Ember / Palette Lava und allgemein bei Glow ≥ 60 %):** Hinter jeder Kugel ein grosser weicher **volumetrischer Glüh-Nebel**: Gauss-Sprite mit Radius `1,6 · R_g`, Farbe der Gruppe, Intensität `0,25 · log10(1 + n_g)`, unscharfe Ränder (σ = 0,45 R_g), dazu ein kleiner heller Partikelkern (die Punkte selbst, Kern-Grösse ×1,3). Ergebnis: grosse, weiche, rot glühende Nebelkugeln mit Partikelkern; Boxed Labels daneben (rechts oben am Kugelrand). Der dunkel-braunrote Hintergrund kommt aus dem Theme (08), nicht aus der Engine.
- **Variante Bubbles** (Schalter unter FORM, wenn Spheres aktiv: `Spheres | Bubbles`): grosse, **voll gefüllte Kreisscheiben** unterschiedlicher Grösse in Palettenfarben, schwebend, mit sanftem Auftrieb; Grösse = Menge. Umsetzung: Partikel füllen die Scheibe gleichmässig (Vogel-Spirale `r = R √((i+0,5)/n)`, `θ = i · 2,39996`), Punktgrösse so, dass die Scheibe geschlossen wirkt (`size = 1,9 · R / √n` in px, min 1,2 px), plus Füll-Sprite in Gruppenfarbe (α 0,35). Scheibenradius `R_g ∝ √n_g` (Fläche = Menge, ehrlich). Auftrieb: jede Scheibe schwebt mit `y(t) = y_0 + 0,015 · sin(2π t / T_g + φ_g)`, `T_g ∈ [7; 11] s`, plus sanfte Abstossung zwischen Scheiben (Kreis-Kollision, weiche Feder) und schwacher Auftrieb nach oben, der durch eine Rückstellfeder zur Ruheposition ausgeglichen wird. Bubbles ist 2D; 3D-Taste schaltet zurück auf Spheres.
- **Klartext:** „How big is each group, side by side?“ → „{k} groups. {g} is the largest, {x}× the size of {g2}.“ (`x` auf eine Nachkommastelle).
- **Grenzfälle:** 1 Gruppe → eine Kugel mittig; > 40 Gruppen → Fold auf 40 + Other.

### 5.6 Shells

- **Mapping:** konzentrische Schalen nach Layer (Grundlage §11.2): Records r = 0,35 (innen), Facts 0,55, Notes 0,75, Lessons/Preferences/Decisions 0,95 (aussen); Directions/Dead Ends auf 0,85.
- **Layout:** Fibonacci-Kugel je Schale; Azimut-Sektor nach Space (gleiche Space-Sektoren auf allen Schalen, sodass Wissen radial über seinen Originalen liegt): Punkte zuerst nach Space sortiert, dann Fibonacci-Index; Dicke ± 0,02 (Rauschen). Links zeigen `derived_from` radial zwischen Schalen (wie Speichen).
- **2D:** Schalen werden zu konzentrischen Ringen in der Bildebene (Vogel-Verteilung im Ringband).
- **Klartext:** „How much of my record has turned into knowledge?“ → „{records} originals → {facts} facts → {notes} notes → {lessons} lessons. {pct}% of originals are cited by a note.“ (`pct` = Records mit mindestens einer Provenance-Zeile / alle Records).
- **Grenzfälle:** leere Schale → nur dünner Kreis `--line` mit Label „No lessons yet“.

### 5.7 Clusters (2D als radialer Sunburst, 3D als volumetrische Kugeln)

- **Mapping:** Gruppierung `Clusters by` (Speaker, Layer, Kind, Project, Space; Standard Space) → `Then by` (Hub, None). Bei ARRANGEMENT rechts: Themen-Cluster aus lens (§4.2).
- **Layout 2D – radialer „Sunburst“:** Die grösste Gruppe bildet einen grossen Kreis in der Mitte; die übrigen Gruppen liegen als Kreise **auf einem Ring darum**, absteigend nach Grösse im Uhrzeigersinn ab 12 Uhr; reicht ein Ring nicht, folgt ein äusserer Ring mit den kleineren Gruppen. Formeln: Mittelkreis `R_0 = 0,34 · √(n_0/n_max)`-normiert; Ring j mit Radius `ρ_j = R_0 + gap + Σ (2 R_max,ring<j) + R_max,j`; Kreisradien `R_g ∝ √n_g`, auf dem Ring so skaliert, dass `Σ 2R_g + G·gap ≤ 2πρ_j` (sonst Überlauf in den nächsten Ring). Innerhalb eines Kreises: Vogel-Spirale (`r_i = R √((i+0,5)/n)`, `θ_i = i · 2,39996`) → gleichmässige Scheibe; mit `Then by = Hub` werden Hubs im Kreiszentrum und ihre Nachbarn spiralförmig darum gelegt. Jeder Cluster trägt einen **farbigen Rand-Ring** (1,5 px, Gruppenfarbe, α 0,8, Radius `R_g + 4 px`) und ein Boxed Label aussen am Ring.
- **Layout 3D:** dieselben Zentren in der Ebene, Punkte im Kugel**volumen**: `r_i = R ∛((i+0,5)/n)`, Richtung per Fibonacci → volumetrische Kugeln aus Partikeln; grösste in der Mitte (Grundlage §11.2). Rand-Ringe werden zu Silhouetten-Kreisen (immer zur Kamera gedreht).
- **Klassisches Circle-Packing** (d3.pack) bleibt als Fallback, wenn > 64 Gruppen sichtbar sind (Sunburst-Ringe würden zu klein); dann gilt „grösste in der Mitte“ über `packSiblings` mit absteigender Sortierung.
- **Interaktion:** Klick auf Rand-Ring = Gruppe wählen (Fokus + Detail „Group“); Doppelklick = in die Gruppe hineinzoomen und mit `Then by` weiter aufteilen (Drill-down, Morph).
- **Klartext:** „What are my main themes?“ → „{k} themes. The largest is {g}, {n} entries; {u} entries are not in a space.“
- **Grenzfälle:** 1 Gruppe → nur Mittelkreis; 1 Mio → Repräsentanten je Gruppe, Kreisflächen aus echten Zählungen.

### 5.8 Folders

- **Mapping:** Baum Space → Project → Conversation (Grundlage §11.2); mit Auto-Ordnern (§5.9b Grundlage) ersetzt „Folder“ die Ebene Project, Inbox als eigene Zeile oben.
- **Layout (Pixel-Raum):** Zeilenhöhe 18 px (Space-Zeilen 22 px), Einrückung 12 px pro Ebene, Label-Spalte 0–220 px, Band von x0 = 232 px bis rechter Rand − 64 px (Count rechtsbündig). Jeder Record seiner Zeile liegt im Band bei `x = x0 + (t − t_min)/(t_max − t_min) · W_band` (gemeinsame Zeitachse über alle Zeilen, wie ein Signal), `y = y_row + gauss(0, 0,22 · h_row)` (geklemmt ± 0,45 h). Dichte = Menge; leere Zeitabschnitte bleiben leer – das Band „rauscht“ proportional zur Aktivität. Aktive Bänder (Aktivität in den letzten 14 Tagen) in Ordnerfarbe/violett, inaktive grau (`--text-3`) (Grundlage §9.3b).
- **Auf-/Zuklappen:** Klick auf Zeile. Kinderzeilen fahren mit Feder auf (Framer Motion 380/34, Stagger 12 ms pro Zeile); die Partikel der zugeklappten Kinder fliessen in die Elternzeile (Morph mit Ursache = Zeile).
- **Virtualisierung:** nur sichtbare Zeilen ± 1 Bildschirm erzeugen Partikel-Ziele; Partikel ausserhalb parken am oberen/unteren Rand (α 0). Scrollen verschiebt die Kamera im Pixel-Raum (kein Neu-Layout).
- **Klartext:** „Where is everything filed?“ → „{f} folders. {i} entries are still in the Inbox.“
- **Grenzfälle:** 10.000 Conversations in einem Projekt → nur Top 200 nach Aktivität als Zeilen, Rest „{n} more“ (eine Zeile, aufklappbar in 200er-Schritten).

---

## 6. Antworten (ANSWERS)

### 6.0 Gemeinsame Regeln

- Jede Antwort rechnet zuerst **Aggregate** aus dem vollen Store (Zählungen je Zelle/Marke), dann füllt sie Partikel in die Marken. Ein Partikel = ein Record (Standard) bzw. bei LOD `w` Records. Fläche einer Marke ∝ Anzahl → die Partikel-Dichte ist in allen Marken gleich (ehrlich lesbar).
- **Füllfunktionen** (deterministisch, Saat = `oid`):
  - `fillRect(rect, n)`: R2-Folge `x = frac(0,5 + i·0,7548776662)`, `y = frac(0,5 + i·0,5698402910)`.
  - `fillBand(lower(x), upper(x), n)`: x über die inverse kumulative Banddicke (256 Stützstellen), y gleichverteilt zwischen den Kurven → gleiche Flächendichte.
  - `fillArc(r0, r1, θ0, θ1, n)`: Fläche-treu: `r = √(r0² + u (r1² − r0²))`, `θ = θ0 + v (θ1 − θ0)` mit (u, v) aus R2.
  - `alongPath(path, n)`: Bogenlänge-gleichmässig, Querstreuung ±1,5 px.
- Scatter aus: Partikel liegen auf Mittellinie (Säulen-Achse, Band-Mitte) bzw. Kontur.
- Zeit-Bins automatisch: Spannweite ≤ 120 Tage → Tag; ≤ 2 Jahre → Woche (ISO); sonst Monat. `Across`/`Down`-Achsen überschreiben das.
- Achsenbeschriftung DOM, Versalien 9–10 px, `--text-3`; Gitter `--line`. Watermark hinter Kreis-Antworten (Chord, Clock), §9.18.
- Zahlenformat überall en-US mit Tausendertrennung („18,932“), Prozente ganzzahlig („<1%“ unter 0,5), Datumsformat „4 Jun 2026“, Monate „Mar 2026“, Uhrzeiten „19:00“.
- Jede Antwort hat Frage + Antwort-Template; die Rechenregel steht dabei (§7 Engine). Gleichstand: frühere Zeit bzw. alphabetisch.
- **0 / 1 / 1 Mio** gilt wie §5.0, plus je Antwort eigene Regeln unten.

### 6.1 Stream – „What is flowing in right now?“

- **Mapping:** Records je Zeit-Bin × Space (Rings/Stacked umstellbar).
- **Layout:** Streamgraph, Baseline „wiggle“ (Byron & Wattenberg), Schichtordnung inside-out nach Einsetzzeit; Glättung Gauss σ = 1,5 Bins; Breite = Canvas − 120 px, Höhe ∝ Max-Summe. Partikel `fillBand` je Schicht und Bin.
- **Variante Ridgeline** (Schalter `Stream | Ridgeline`): viele halbtransparente, gestapelte Bergkamm-Linien, eine pro Space (bzw. Label/Kind), Zeilenabstand 28 px, Amplitude normiert je Zeile mit Überlappung bis 2,2 Zeilen; Linie 1 px + Füllung α 0,08 in Gruppenfarbe (bei Lava lachs/pfirsich), Partikel entlang der Kammlinie und darunter in abnehmender Dichte; kleine Boxed Labels an den Spitzen (globales Maximum jeder Zeile, mit Kollisionsvermeidung).
- **Achsen:** Zeit unten; Legende rechts (Space-Farben).
- **Antwort:** „Most of the last 30 days went to {space}, {pct}%. {space2} is rising fastest, +{rise}%.“ Regel: Anteil je Space in [heute−30, heute]; Anstieg = (Zählung letzte 30 Tage / vorherige 30 Tage − 1) für Spaces mit ≥ 20 Einträgen.
- **Grenzfälle:** < 3 Bins → Säulen statt Stream (gleiche Partikel); keine Einträge in 30 Tagen → „Nothing came in during the last 30 days. Last entry: {date}.“

### 6.2 Flow – „Where do my topics go?“

- **Mapping:** Sankey Space → Project → Kind (Grundlage §11.3).
- **Layout:** drei Spalten bei x = 0, 0,5, 1 (Canvas-Breite − 200 px), Knotenhöhen ∝ Zählung, Abstand 6 px; Knotenreihenfolge per Barycenter (6 Iterationen) zur Kreuzungsminimierung; Bänder als Bézier-Ribbons. Projekte < 1,5 % → „Other“.
- **Partikel fliessen:** Jeder Record läuft seinen eigenen Pfad Space → Project → Kind: `pos = alongPath(path_i, u_i(t))`, `u_i(t) = frac(hash01(oid) + t / T)`, `T = 12 s` (Calm 24 s, Off: stehend auf `u = hash01`). Dadurch sieht man den Fluss.
- **Antwort:** „Most of {space} ends up in {project}, {n} entries, mostly as {kind}.“ Regel: grösster Space; dessen grösstes Projekt; dessen häufigster Kind.
- **Grenzfälle:** keine Projekte → zweistufig Space → Kind.

### 6.3 Chord – „Which areas are connected, and by what?“

- **Mapping:** Gruppen nach `Rings`/Clusters-Achse (Standard **Speaker**; Spaces wählbar). Matrix `M_ab` = Anzahl Einträge, die eine Verbindung zwischen Gruppe a und b tragen: bei Speaker die Antwort-Beziehung innerhalb einer Conversation (Record von b folgt direkt auf Record von a), bei Spaces Links zwischen Objekten verschiedener Spaces.
- **Layout:** Kreis R = 1, Bogenwinkel ∝ Zeilensumme, Abstand 0,02 rad; Partikel der Gruppe auf dem Bogenband `[0,96 R; 1,03 R]` per `fillArc`; Sehnen als Ribbons (quadratische Bézier über Zentrum, Breite ∝ `M_ab`), Füllung α 0,10, Kontur 1 px. Mit Links-Toggle laufen einzelne Puls-Lichter auf den stärksten 12 Sehnen (Periode 3 s).
- **Antwort:** „The strongest bridge is between {a} and {b}, {n} entries.“ (Grundlage-Beispiel: „…between user and assistant, 18,932 entries.“) Regel: `argmax M_ab` für a ≠ b.
- **Labels:** Gruppenname aussen am Bogen, tangential, Boxed.
- **Grenzfälle:** eine Gruppe → Vollkreis ohne Sehnen, Antwort „Only one area so far: {a}.“

### 6.4 Clock – „What is my rhythm by hour, weekday and season?“

- **Mapping:** `Around` (Hour of the day, Weekday, Month), `Rings` (Space, Project, Speaker).
- **Layout (glatt):** Polar, 00:00 oben, im Uhrzeigersinn: `θ = 2π · (hour + minute/60)/24`; Ringe = Gruppen von innen nach aussen (`spaces.sort`), Ringband `[r_k, r_k + Δr]`; Partikel per `fillArc` im Stunden-Sektor ihres Rings, Dichte zeigt Rhythmus. Pro Ring eine radiale Histogramm-Kontur (1 px, Gruppenfarbe) mit Radius `r_k + Δr · count/count_max`.
- **Variante Segmente** (Schalter `Smooth | Blocks`): segmentierte radiale Balken – je Stunde × Ring ein Balken aus **Blöcken** (Blockhöhe 6 px, Lücke 2 px; Anzahl Blöcke = `ceil(count / perBlock)`, `perBlock` so, dass der grösste Balken 12 Blöcke hat); Partikel füllen die Blöcke. Aussen am Ring **viele kleine Labels rundum**: jede Stunde „00 … 23“ (bzw. Wochentage/Monate), Werte bei Counts an der Balkenspitze, kollisionsfrei radial versetzt.
- **Antwort:** „Busiest at {hh}:00, most of all {space} at {hh2}:00.“ Regel: `argmax_h Σ count(h)`; danach `argmax_(space,h) count(space,h)`. Bei Weekday: „Busiest on {weekday}, …“; Month: „Busiest in {month}, …“ (Jahreszeit).
- **Grenzfälle:** alle Einträge in einer Stunde → ein Sektor; Watermark dahinter.

### 6.5 Calendar – „When was I active?“

- **Mapping:** Tage. Raster aus **Monaten als Spalten** und **Tagen als Zeilen** (1–31), jeder Tag eine kleine Zelle (10 × 10 px, Lücke 2 px) aus Partikeln (`fillRect`, max. 64 Partikel pro Zelle, darüber Repräsentanten); aktive Tage heller/farbig (Farbe nach Colour, Standard Space-Mehrheit des Tages), leere Tage als 1-px-Kontur `--line`. Monatsnamen **unten** („JAN … DEC“, mit Jahr beim Jahreswechsel). Mehr als 18 Monate → mehrere Spaltenblöcke nebeneinander bzw. horizontales Scrollen.
- **Helligkeit:** `0,25 + 0,75 · (count/count_p95)^0,6`, geklemmt.
- **Antwort:** „Written on {d} days, the longest run {k} days in a row, to {date}.“ Regel: `d` = Tage mit ≥ 1 Record des Menschen (author human); längste Serie aufeinanderfolgender Kalendertage mit ≥ 1, bei Gleichstand die jüngste; `date` = letzter Tag der Serie.
- **Grenzfälle:** 1 Tag → „Written on 1 day so far, {date}.“; Zeitraum-Filter begrenzt die Spalten.

### 6.6 Returns – „What do I keep coming back to?“

- **Mapping:** Themen (Entities mit ≥ 5 Erwähnungen, sonst Cluster); Zeitpunkte der Erwähnungen.
- **Layout:** eine Zeile pro Thema (Top 24 nach Anzahl Rückkehren), x = Zeit. Eine **Rückkehr** = Erwähnung nach einer Pause ≥ G (G = 14 Tage). Für jede Rückkehr ein Bogen von der letzten Erwähnung vor der Pause zur Rückkehr; Bogenhöhe `∝ log(1 + gapDays)`, gezeichnet als Ribbon 1 px; Partikel an den Erwähnungs-Zeitpunkten (gestapelt in y bei gleicher Woche).
- **Antwort:** „You keep coming back to {topic}: {k} returns, the longest after {gap} days.“ Regel: Thema mit meisten Rückkehren; `gap` = grösste Pause dieses Themas.
- **Grenzfälle:** keine Rückkehr → „Nothing has come back after a break of 14 days or more yet.“

### 6.7 Lifelines – „How long did projects live?“

- **Mapping:** Projekte; erste und letzte Aktivität, Dichte.
- **Layout:** eine Zeile pro Projekt (Order: Start, Name, Count), Linie von erster bis letzter Aktivität (1 px `--line-strong`), darauf Partikelband mit Dicke ∝ Wochen-Aktivität (`fillBand`); Lücken > 30 Tage als unterbrochene Linie. Heute-Linie senkrecht.
- **Antwort:** „{n} projects. The longest-lived is {p}, {months} months. {m} are still active.“ Regel: aktiv = Aktivität in den letzten 14 Tagen; Monate gerundet auf ganze.
- **Grenzfälle:** Projekt mit einem Tag → Punkt mit Label.

### 6.8 Balance – „User vs. AI – who talks how much?“

- **Mapping:** pro Space (Rings) Einträge bzw. Tokens (Counts-Toggle wechselt zwischen „entries“ und „words“) nach Speaker: links user, rechts assistant + machine (machine heller abgesetzt).
- **Layout:** Diverging Bars um eine Mittelachse, Zeilen nach Gesamtmenge; Partikel `fillRect` je Seite. Mittelachse 1 px `--line-strong`.
- **Antwort:** „You write {pct}% of all words. The AI talks most in {space}, {ratio}:1.“ Regel: Wortanteil = Tokens human / alle Tokens; `ratio` = max über Spaces von Tokens (assistant+machine) / Tokens user, eine Nachkommastelle.
- **Grenzfälle:** Space ohne KI-Einträge → nur linke Seite, Ratio wird ausgelassen.

### 6.9 Waves – „Are there phases?“

- **Mapping:** gestapelte Wellen je Kind (Grundlage §11.3) über Zeit.
- **Layout:** Ridgeline je Kind (wie §6.1 Ridgeline, Zeilenabstand 34 px, Amplitude normiert je Zeile, Glättung σ = 2 Bins), Partikel unter der Kammlinie (`fillBand` zwischen Basis und Kamm). Skala linear/log umschaltbar (Table builder §12c der Grundlage nutzt denselben Renderer mit gemeinsamer Achse statt Stapel).
- **Antwort (Phasen gefunden):** „Yes: {kind} comes in phases about every {period} days, strongest in {month}.“ **Keine Phasen:** „No clear phases; {kind} is steady.“ Regel: für jedes Kind Autokorrelation der täglichen Zählung (Mittelwert entfernt) im Bereich 5–120 Tage; Phase, wenn höchster Peak ≥ 0,3; berichtet wird das Kind mit dem höchsten Peak; `month` = Monat mit der grössten geglätteten Amplitude.
- **Grenzfälle:** Spannweite < 30 Tage → „Not enough time yet to see phases (needs 30 days).“

### 6.10 Columns – „How much did I write over time, and of what?“

- **Mapping:** gestapelte Monatssäulen (Across = Month/Week), Stapel = Kind („What it is“) oder Colour-Achse; kumulierte Linie; Legende rechts (Grundlage §11.3).
- **Layout:** Säulenbreite `0,72 · Spaltenbreite`, Höhe ∝ Anzahl (gemeinsame Skala), Stapel-Reihenfolge nach Gesamtgrösse (grösste unten); Partikel `fillRect` je Stapelsegment. Kumulierte Linie auf zweiter Skala (rechts), 1 px `--text`, mit kleinen Partikeln an den Stützpunkten.
- **Antwort:** „{total} in all over {months} months, the most in one: {max}.“ (Grundlage-Beispiel: „47,834 in all over 9 months, the most in one: 18,816.“)
- **Grenzfälle:** ein Monat → eine Säule, kumulierte Linie entfällt.

### 6.11 Bars – „What is the largest?“

- **Mapping:** Gruppen nach Achse `Down` (Standard Space; Project, Folder, Kind, Speaker, Source, Tag), Wert = Einträge.
- **Layout:** horizontale Balken, absteigend (Order: Count/Name/Date), Top 20 + „Other“, Balkenhöhe 14 px, Abstand 6 px; Partikel `fillRect`.
- **Antwort:** „{group} is the largest: {n} entries, {pct}% of all.“
- **Grenzfälle:** Gleichstand → alphabetisch; 1 Gruppe → 100%.

### 6.12 Ranks – „What is rising, what is falling?“

- **Mapping:** Rang der Top-10-Gruppen je Periode (Monat).
- **Layout:** Bump-Chart: x = Periode, y = Rang (1 oben), Linien je Gruppe (1,5 px, Gruppenfarbe), an jedem Knoten ein Partikel-Cluster mit Grösse ∝ Anzahl; Gruppen, die aus den Top 10 fallen, laufen nach unten aus.
- **Antwort:** „Rising: {g} (from #{a} to #{b}). Falling: {g2} (#{c} → #{d}).“ Regel: Rang im Mittel der letzten 3 Perioden vs. der 3 davor; grösste Verbesserung bzw. Verschlechterung.
- **Grenzfälle:** < 2 Perioden → „Ranks need at least two months.“

### 6.13 Quiet – „What have I forgotten?“

- **Mapping:** Gruppen (Projekte, Ordner, Themen), Tage seit letzter Aktivität.
- **Layout:** Konstellation: x = Tage seit letzter Aktivität (log-Skala, 1 → 1.000), y = Gruppengrösse (log), jede Gruppe ein Partikel-Ballen (Vogel-Disk, Radius ∝ √n). Gruppen ruhig ≥ X Tage (Slider im Panel, Standard 30) bleiben hell, Rest gedimmt auf 8 % (Grundlage §11.3). Senkrechte Linie bei X.
- **Antwort:** „{n} areas have been quiet for over {X} days. The biggest is {g}, silent since {date}.“
- **Grenzfälle:** nichts ruhig → „Nothing has gone quiet for {X} days.“

### 6.14 Strata – „How did my thinking grow over the years?“

- **Mapping:** eine waagrechte Schicht pro Jahr (bei < 2 Jahren pro Monat), neueste oben (Grundlage §11.3).
- **Layout:** Schichtdicke ∝ Anzahl (min 6 px); innerhalb der Schicht x nach Space (Abschnitte nach Anteil, sortiert) und darin nach Zeit; leichte Wellung der Schichtgrenzen (`0,6 · noise`, wie Gestein). Records als Partikel. **Directions** als hellere Einschlüsse: grössere Punkte (×2,2), weiss-violett, stärkerer Glow. **Dead Ends** als dunkle Einschlüsse: Dark-Pass (§1.13), Scheibe in `--bg` mit Rand `--line-strong`, Durchmesser 7 px.
- **3D-Variante:** Schichten erhalten Tiefe (z nach Projekt), wie ein Bohrkern.
- **Antwort:** „Your record grew from {a} entries in {first} to {b} in {last}. {d} directions and {e} dead ends are embedded.“
- **Grenzfälle:** eine Periode → eine Schicht, Antwort ohne „grew from“.

### 6.15 Seals – „What is proven?“

- **Mapping:** Blöcke (06): ein Tag = ein Block-Glyph; Zustände sealed (hohl), stamped-pending (hohl + kleiner pulsierender Punkt), stamped-confirmed (voll), broken (rot, Token `seal.broken` aus 08), open (heute: gestrichelte Kontur).
- **Layout:** Kalender wie §6.5 (Monate als Spalten, Tage als Zeilen), Glyph-Durchmesser 9 px; um jeden Glyph kleine Satelliten-Punkte, Anzahl `ceil(log2(1 + entries))`, auf Kreisbahn r = 8 px (zeigen, wie viel der Block enthält). Rechts eine senkrechte **Kette** der letzten 14 Blöcke als Kettenglieder (Linien-Renderer), Fingerprint-Kürzel in Mono daneben.
- **Antwort:** „{s} of {d} days are sealed, {t} publicly stamped. The chain is intact.“ bzw. „… The chain is broken on {date}.“ Regel aus `blocks.status` und letzter Ledger-Prüfung (06).
- **Grenzfälle:** keine Blöcke → „Your first block will be sealed at midnight.“

### 6.16 Origins – „Human or machine?“

- **Mapping:** Authorship: weiss = human, violett = machine, grau = quoted (Grundlage §11.3; Farben über Sonderzeile der LUT).
- **Layout:** drei horizontale Bahnen (human oben, machine Mitte, quoted unten), x = Zeit, Partikel gauss-gestreut in der Bahn. Linien von Maschinen-Antworten mit Reaktion kept/revised/followed zum Record des Menschen, der sie aufgreift (aus Authorship-Ableitung 04/05), farbig nach Reaktion (kept `--text`, revised lilac, followed green; rejected nur als kurzer grauer Strich nach unten). Max. 20k Linien.
- **Antwort:** „{h}% of your record is your own words. You kept {k}% of what the AI said and rejected {r}%.“ Regel: `h` = Records author human / alle; `k`, `r` = Anteil Maschinen-Records mit Reaktion kept(+revised+followed) bzw. rejected, unter denen mit bekannter Reaktion.
- **Grenzfälle:** keine Maschinen-Einträge → „Everything here is in your own words.“

### 6.17 Directions – „Which ideas are open, which came true?“

- **Mapping:** Directions mit Versuchen (verlinkte Records) und Outcome (Grundlage §5.9).
- **Layout:** eine Lebenslinie pro Idee (sortiert nach erstem Auftauchen): Startpunkt (grösserer Punkt, Datum des ersten Ledger-Eintrags), Versuche als Punkte entlang der Linie, Outcome-Glyph am Ende; Farbe nach Status: open `pale`, tested `periwinkle`, held `green`, failed `pink`, dropped `--text-3` (Tokens aus 08). Dead Ends desselben Themas als kurze dunkle Abzweige.
- **Antwort:** „{o} ideas are open. {h} came true; the oldest is from {date}. {d} are due this month.“ Regel: `h` = Status held; `date` = erstes Auftauchen der ältesten gehaltenen Idee; `d` = Hypothesen mit Prüfdatum (`24_pruefdatum_hypothesen.md`), die noch auf die Antwort des Menschen warten und deren Stichtag spätestens am letzten Tag dieses Monats liegt (überfällige zählen mit). Der dritte Satz steht nur, wenn es mindestens eine solche wartende Hypothese gibt („1 is due this month.“, „0 are due this month.“); ohne Prüfdaten bleibt die Antwort zweisätzig.
- **Grenzfälle:** keine Directions → „No ideas recorded yet. Say ‘what if…’ and CORTEX will keep it.“

---

## 7. Klartext-Engine (Frage und Antwort)

- **Templates** liegen in `src/canvas/plaintext/templates.en.ts`: pro Form/Antwort `question`, `answer`, optional `answerEmpty`, `answerVariant`. Platzhalter `{name}` mit Formatierer (`{n:int}`, `{pct:pct}`, `{date:date}`, `{hh:hour}`).
- **Rechnung:** Der Layout-Worker liefert `sentenceInputs` mit (§1.4); die Engine setzt ein. Alle Zahlen stammen aus dem vollen Store und respektieren Filter, Zeitraum, Hide unsorted, Split (bei Split: Satz über die grösste Teilgruppe plus „across {k} splits“).
- **Aktualisierung:** höchstens alle 500 ms (Import läuft). Geänderte Zahlen rollen (Zahlenrolle, §9.15); geänderte Wörter scrambeln nur im geänderten Token.
- **Optional umformuliert durch die KI** (Grundlage §11.3): nur wenn ein KI-Anbieter erlaubt ist und der Mensch „Rephrase answers“ einschaltet. Prüfung: Jede Zahl und jeder Name aus `sentenceInputs` muss wortgleich im Ergebnis stehen, Länge ≤ 160 Zeichen; sonst bleibt das Template. Der Prompt enthält nur die Zahlen und Gruppennamen, keine Inhalte.
- **Regeln:** nie mehr als zwei Sätze; keine Wertungen über Gesundheit oder Psyche (Grundlage §10.13); bei LOD immer exakte Zahlen.

---

## 8. Der Director (zentrale Choreografie)

### 8.1 Aufgabe

Ein Modul (`src/canvas/director/Director.ts`) orchestriert alle grossen Animationen: Warteschlange, Prioritäten, Abbruch, Rückwärtslauf (Grundlage §9.3d). Kein Signature-Modul startet sich selbst; jedes stellt eine Anfrage.

```ts
type Channel = 'major' | 'overlay' | 'micro';
type Priority = 0 | 1 | 2 | 3 | 4;   // 0 user interrupt, 1 user navigation, 2 AI action, 3 system event, 4 ambient
type AbortMode = 'snap' | 'fast' | 'reverse';
interface SequenceSpec<P> {
  id: SignatureId;               // 'boot' | 'birth' | 'morph' | 'dimension' | 'click' | 'recall' | …
  channel: Channel;
  priority: Priority;
  reversible: boolean;
  coalesceKey?: string;          // e.g. 'recall' merges consecutive recalls
  ttlMs?: number;                // drop if still queued after this time
  minIdleMs?: number;            // only start after user idle (e.g. seal)
  run(ctx: SequenceContext, params: P): SequenceHandle;
}
interface SequenceHandle {
  done: Promise<'completed' | 'aborted'>;
  abort(mode: AbortMode): void;
  reverse?(speed?: number): Promise<void>;   // undo
  progress(): number;
}
interface Director {
  request<P>(spec: SequenceSpec<P>, params: P): Ticket;
  cancel(ticket: Ticket, mode?: AbortMode): void;
  undoLast(): Promise<boolean>;
  isMajorRunning(): boolean;
  readonly motion: 'full' | 'calm' | 'off';
  readonly clock: Clock;         // real or virtual (§11, §12)
}
```

### 8.2 Regeln

| Regel | Inhalt |
|---|---|
| Kanal `major` | höchstens **eine** Sequenz gleichzeitig (Boot, Geburt, Morph, 2D↔3D, Kristallisation, Proof, Verschmelzen, Undo-Rücklauf, Screensaver) |
| Kanal `overlay` | höchstens 3 gleichzeitig (Suchlicht, grosses Zitat, Banner, Lesson-Blitz, Zeitstempel-Strahl, Funken), dürfen über `major` laufen |
| Kanal `micro` | unbegrenzt, aber gedeckelt durch Ressourcen (8 Schockwellen, 256 Licht-Pulse, 3 Suchwellen) |
| Gleiche oder höhere Priorität (kleinere Zahl) trifft laufende `major` | Morph → Morph: **Umlenken** (§3.6); andere: laufende wird mit `fast` beendet (≤ 300 ms), dann Start |
| Niedrigere Priorität | kommt in die Warteschlange (max. 8 Einträge, älteste niedrigste fällt heraus) |
| Coalescing | gleiche `coalesceKey` in der Warteschlange werden zusammengeführt (z. B. 5 Recalls → 1 mit allen Treffern) |
| TTL | Lesson-Blitz 10 s, Recall 4 s, Zeitstempel 60 s; Siegel unbegrenzt, aber mit `minIdleMs = 5.000` |
| Eingabe des Menschen | jede Maus-/Tastatureingabe bricht Priorität 4 sofort ab (Screensaver ≤ 1 Frame) und Priorität 3 mit `fast` |
| Esc | bricht die laufende `major` mit `fast` ab bzw. lenkt Morph zurück |
| Motion-Modus | wird beim Start jeder Sequenz gelesen; Sequenzen implementieren Full, Calm und Off |
| Fenster unsichtbar | Warteschlange friert ein; Sequenzen mit TTL verfallen, Siegel wird als Kurzfassung (Calm) beim nächsten Sichtbarwerden gezeigt |

### 8.3 Zeitsteuerung

- Eine einzige Uhr: `Director.clock` (rAF-Zeit oder virtuelle Zeit). GSAP läuft über `gsap.ticker.remove(gsap.updateRoot)` und wird von der Director-Schleife mit dieser Uhr getrieben (`gsap.updateRoot(clock.seconds)`), `lagSmoothing(0)`. Framer Motion bekommt dieselbe Uhr über das globale Frame-Loop-Setup (`MotionGlobalConfig`/`frameloop` mit manueller Zeit im Testmodus) bzw. im Film-Modus über die virtuelle `performance.now`/`requestAnimationFrame` (§11.4).
- Engine-Uniforms (progress, chroma, curlAmp, Suchlicht …) sind normale Objekte, die GSAP-Timelines tweenen; die Engine liest sie einmal pro Frame.
- Jede Sequenz schreibt Marken in `performance.mark('cx:<id>:<phase>')` → Tests (§13) prüfen Zeitachsen.

### 8.4 Undo als Rücklauf

Umkehrbare Sequenzen (Morph, Ordner verschmelzen, Filter, Talk-to-it-Ansichtswechsel, Zeitfenster) speichern beim Start ihren **Rückweg**: vorherige Ziele (`targetA`-Snapshot als GPU-Puffer-Kopie, ≤ 34 MB, höchstens die letzten 3), Kamera-Zustand, Panel-Zustand. `undoLast()` spielt die Sequenz rückwärts: Ankerbahn mit `a(τ)` von 1 nach 0, Curl-Vorzeichen −1, Rauschzeit rückwärts, Tempo 1,25×, Stagger umgekehrt (zuletzt gestartete Gruppen zuerst). Banner „Undone“ (Text aus 08). Nicht umkehrbare Ereignisse (Siegel, Zeitstempel) werden durch Undo nie berührt.

### 8.5 Motion-Modi und „Bewegung reduzieren“

| Modus | Bedeutung |
|---|---|
| **Full** | alles wie in diesem Dokument |
| **Calm** | Amplituden ×0,35, kein chromatischer Versatz, kein Glitch, Velocity-Stretch ≤ 1,5×, Schockwellen-Radius ×0,5 ohne Verdrängung, Sequenzen auf ≤ 600 ms (ausser Morph: 900 ms ohne Strömungsfeld-Höhepunkt), kein Screensaver-Flug (nur langsame Drehung) |
| **Off** | nur Überblendungen (Grundlage §9.3d): Morph = Überblendung 240 ms (alte Positionen blenden aus, neue ein, beide Zustände werden dafür gerendert), keine Partikelbewegung, kein Funkeln, keine Text-Scramble/Split-Flap (Text erscheint mit 120 ms Fade), kein Screensaver |

`prefers-reduced-motion: reduce` (macOS „Bewegung reduzieren“) setzt den Modus auf **Off**, solange der Mensch nicht ausdrücklich Calm gewählt hat; Full ist dann nur nach Bestätigung im Einstellungs-Drawer wählbar. Änderung der Systemeinstellung wirkt sofort (Media-Query-Listener).

---

## 9. Signature-Animationen (Storyboards)

Notation: Zeiten in ms ab Auslösung. „Komponenten“ nennt Shader/Module. **Abbruch** = Verhalten bei Abbruch. **Calm/Off** = Varianten. Jede Animation hat einen Demo-Namen für `cortex demo <name>` (§12).

### 9.1 App-Start (Boot) · `boot` · major, P1 · max. 2.000 ms

| t | Geschehen |
|---|---|
| 0 | Schwarz (`--bg`). Shader kompilieren parallel (bei WebGL2 über `KHR_parallel_shader_compile`); Snapshot-Stream startet. |
| 0–120 | Ein einzelner Punkt in der Mitte blendet ein (2 → 4 px, `--text`). |
| 120–620 | Er pulsiert zweimal wie ein Herzschlag (Skalierung 1 → 1,8 → 1, Glow-Impuls, „lub-dub“ bei 120 und 330 ms). Ist die Engine bei 620 noch nicht bereit, pulsiert er weiter (max. bis 900 ms). |
| 620 | **Zerplatzen:** alle Partikel starten im Zentrum, Geschwindigkeit `v_i = 2,2 · (0,6 + 0,8·rand) · normalize(0,7 · dir(target_i) + 0,3 · randDir)`; Schockwellen-Ring vom Zentrum (§9.5). |
| 620–1100 | Federsteifigkeit rampt von 0 auf `morph` (k 120); Curl-Feld mit Morph-Amplitude. |
| 620–1900 | Partikel formen die zuletzt offene Ansicht, gestaffelt von innen nach aussen. |
| 200–1400 | Panel-Linien zeichnen sich wie mit dem Stift (§9.15). |
| 300–1500 | Text-Scramble aller sichtbaren UI-Texte (Sidebar ab 300, lens ab 420, Canvas-Kopf ab 520, SPACES-Tabelle ab 600), links nach rechts. |
| 800–1500 | Zähler rollen auf ihre Werte. |
| ≤ 2000 | Ende; Director gibt frei. Lädt der Snapshot noch, steht oben „Living files are loading.“ und neue Partikel fliegen einzeln ein. |

Komponenten: `boot.ts`, Sim-Uniform `springRamp`, `ShockwaveSystem`, `TextScramble`, `LineDraw`, `Odometer`. **Abbruch** (Klick/Taste): `fast` – Federn auf `snap`, Texte sofort aufgelöst, Linien voll, Ende ≤ 180 ms. **Calm:** kein Zerplatzen; Punkte blenden an ihren Zielen gestaffelt in 900 ms ein, Texte Fade 200 ms. **Off:** Überblendung 200 ms. **0 Daten:** Punkt pulsiert und bleibt als atmender Keim (Leerzustand).

### 9.2 Geburt des Gehirns (erster Import) · `birth` · major, P3 (läuft solange der erste Import läuft)

Phasen sind an den Import-Fortschritt gekoppelt, mit Mindestdauern, damit kleine Importe nicht verpuffen (Gesamt bei kleinen Importen ≤ 12 s):

| Phase | Mindestdauer | Geschehen |
|---|---|---|
| A Rückenmark | 2.500 ms | Erste Records erscheinen an der Spitze des Marks und **steigen wie Biolumineszenz** am Mark entlang nach oben zu ihren Slots (Curl „Geburt“, Helligkeit flackert 0,6–1,4); das Mark wächst von unten nach oben. Nervenäste sprießen, sobald ihre Quelle erste Records liefert (Ast wächst von der Wurzel zur Spitze, 900 ms). |
| B Hirnstamm | 1.500 ms | ab 30 % der Records bzw. nach Phase A; der Stamm füllt sich, Punkte verdichten sich nach oben. |
| C Krone | 4.000 ms | ab 60 % oder bei der ersten Note/Conversation-Proto-Krone: Die Krone breitet sich **wie ein Feuerwerk in Zeitlupe** aus: Kronen-Partikel starten am Hirnstamm-Kopf, fliegen radial auf Bahnen (Anfangsgeschwindigkeit 1,6, Feder rampt über 1.500 ms), mit Velocity-Stretch und Bloom-Glühen. |

Begleitend:
- **Funken:** Jeder importierte Eintrag ist ein Funke, der von der Quelle am Bildschirmrand (eigene Mono-Kürzel-Glyphen in Boxed Labels, z. B. „CC“ Claude Code, „GPT“, „GEM“, „MD“ – keine fremden Logos, Grundlage §0) quer über den Bildschirm fliegt und an seinem Platz einrastet: Bahn = kubische Bézier vom Quellanker zum Ziel, Dauer 900–1.400 ms, plus Curl, Ankunft mit Blitz (Helligkeit 3× → 1 in 300 ms, Flag `NEW`). Höchstens 600 Funken/s; bei höherer Rate steht ein Funke für `b` Einträge, die übrigen blenden am Slot ein. Zähler bleiben exakt.
- **Split-Flap-Zähler** im Canvas-Kopf: „records 12,480 · conversations 312 · sources 4“ (§9.15).
- Status „Living files are loading.“

Komponenten: `birth.ts`, `SparkSystem` (Funken = temporäre Partikel im selben Puffer-Bereich „fx“, 4.096 Slots), Pendel-Uniforms, `SplitFlap`. **Abbruch** („Skip“ oder Klick): Rest in 600 ms zu Ende spielen, Import läuft weiter, weitere Ankünfte wie Calm. **Calm:** keine Flüge; Punkte blenden an ihren Slots in Import-Reihenfolge ein, Wachstum von unten nach oben bleibt; Zähler rollen ohne Flap. **Off:** Punkte erscheinen in Schüben alle 500 ms mit 200 ms Fade.

### 9.3 Form-Wechsel (Morph) · `morph` · major, P1 · 1.200 ms

Vollständig in §3.5. Komponenten: `morph.ts`, `morphAnchor` (Shader), `GlitchPass` (wenn grosser Wechsel), `ChromaPass`, Labels. **Abbruch:** Umlenken (§3.6). **Calm:** 900 ms, Curl-Höhepunkt 0,15, keine Chroma. **Off:** Überblendung 240 ms.

### 9.4 2D ↔ 3D · `dimension` · major, P1 · 1.400 ms

Vollständig in §3.7. Komponenten: `dimension.ts`, Kamera-Federn, `DofPass`. **Abbruch:** `fast` (Feder `snap` auf `u`). Calm/Off siehe §3.7.

### 9.5 Klick / Auswahl (Schockwelle) · `click` · micro

| t | Geschehen |
|---|---|
| 0 | Ring im Bildschirmraum am Klickpunkt: `r(t) = 220 px · (1 − e^{−t/140 ms})`, 1 px `--text`, Deckkraft 0,6 → 0 über 600 ms. |
| 0–450 | Kraft auf Partikel in der Wellenfront: `a = 900 px/s² · exp(−((d − r(t))/18 px)²)` radial nach aussen (in Weltkraft umgerechnet über `worldPerPixel`), Rückfedern mit Preset `shock` (12,6 % Überschwingen). |
| 0–300 | Gewählter Punkt: Grösse ×1,6 → 1 (Feder `pop`), Helligkeits-Impuls 2,5×. |
| 80–(80 + 25·k) | Links des gewählten Objekts leuchten **nacheinander** auf: Licht-Puls läuft vom Punkt zum Nachbarn (Dauer 380 ms je Link, Start-Stagger 25 ms, nach Gewicht sortiert, max. 24 animiert, Rest nur heller). |
| 180 | Detail-Spalte fährt ein (08). |

Abbruch: neue Klicks addieren Wellen (max. 8, älteste verfällt). **Calm:** Ring 300 ms, keine Verdrängung, Links mit 120 ms Fade gestaffelt 40 ms. **Off:** nur Auswahl-Hervorhebung.

### 9.6 Maus-Magnetismus · `magnet` · micro (dauerhaft)

Kraft im Umkreis `R = 90 px` (Bildschirm) um den Cursor: `F = M · (1 − d/R)² · dir · (0,4 + 0,6 · clamp(v_cursor / 800 px/s, 0, 1))`; Modus (Einstellungs-Drawer → Motion → Magnetism: Repel / Attract / Off; Standard Repel). Maximalauslenkung 6 px (Repel) bzw. 4 px (Attract), Feder `hold` zieht zurück. Labels im Umkreis 120 px werden heller (`--text-2` → `--text`, 120 ms). Während Morphs 30 % Stärke. **Calm:** max. 2 px. **Off:** aus.

### 9.7 KI denkt (Recall, „neuronales Feuern“) · `recall` · overlay, P2

Auslöser: Ereignisse aus 05/07 `recall.start {client, query, displayable}`, `recall.hit {ids, scores}` (gestreamt), `recall.done {count}`.

| t | Geschehen |
|---|---|
| 0 | **Grosses Zitat** der Anfrage (§9.16), wenn `displayable` (nur lokale Anzeige; im Film nur Demo-Akte). Zähler „reading 0 entries“ (Mono, `--text-2`) erscheint unter dem Zitat. |
| 200 | **Suchlicht** (§9.17) auf den Cluster mit der höchsten Summe der Trefferscores; Kamera neigt sich (§2.4). |
| ab erstem `hit` | **Funken:** Treffer nach Score sortiert; ein Licht-Puls (12 px lang, Farbe `--text`, Bloom-stark) läuft vom Treffer i zum Treffer i+1 entlang des kürzesten Link-Pfads im Graphen (BFS ≤ 3 Hops, sonst direkter Bogen), Geschwindigkeit 2,4 Einheiten/s. Erreichte Treffer glühen auf (Impuls 2,5×, Abklingen 900 ms) und tragen `highlight`. Max. 64 gleichzeitige Funken; Anzahl ≈ `min(200, 8 · log2(1 + reads))`. |
| parallel | Dünne Linien (α 0,15) verbinden die gelesenen Punkte nacheinander mit der Canvas-Mitte unter dem Zitat (Grundlage §9.4). |
| laufend | Zähler zählt mit („reading 214 entries“). |
| 2.000 nach Zitat | Zitat blendet aus (400 ms). |
| `done` + 600 | Funken klingen aus, Suchlicht blendet in 500 ms aus, Highlights bleiben 3 s, dann normal. |

Dauer: mindestens 1.600 ms, höchstens 4.000 ms (darüber läuft nur noch der Zähler). Läuft ein Morph, startet das Zitat erst nach `morph.done`. Komponenten: `recall.ts`, `PulseSystem` (Link-Pulse), `SearchlightPass`, `BigQuote`, `LineOverlay`. **Abbruch:** Esc blendet Overlay in 200 ms aus, Highlights bleiben. **Calm:** keine Funken; Treffer leuchten nacheinander (Stagger 40 ms), Zitat ohne Scramble, Suchlicht statisch. **Off:** Treffer markiert, Zitat 2 s statisch.

### 9.8 KI antwortet · `answer` · overlay, P2

Text streamt in der „Your AI“-Spalte (08). Jedes Quellen-Kürzel (`rec_8812`) blitzt beim Erscheinen (Hintergrund `--active-bg` 120 ms → transparent) und eine feine Linie (SVG-Overlay über Canvas und Spalte, 1 px `--text`, α 0,6) zieht vom Kürzel zum Punkt im Gehirn: zeichnen 260 ms, halten 900 ms, ausblenden 400 ms; der Punkt blitzt (Impuls 2×). Max. 5 Linien gleichzeitig; liegt der Punkt ausserhalb, zeigt ein Randpfeil die Richtung. Hover über ein Kürzel zeigt die Linie erneut. **Calm:** keine Linienanimation, Punkt-Highlight. **Off:** Highlight ohne Blitz.

### 9.9 Suche tippen (Welle) · `search` · micro

- **Unter 16 ms:** `search-index.worker` hält einen Trigramm-Index (Roaring-Bitmaps) über Titel, erste 160 Zeichen und Entity-Namen jedes Objekts (≈ 30–60 MB bei 100k, nur lokal im Worker-Speicher). Pro Tastendruck: Bitset der Kandidaten in ≤ 8 ms, Upload in die `highlight`-Textur (R8, partielle Updates ≤ 1 ms). Das vollständige FTS-Ergebnis aus dem Backend (≤ 150 ms) ersetzt das Bitset danach mit einer zweiten, schwächeren Welle.
- **Welle:** Front läuft von der Sidebar (Suchfeld) nach rechts durch den Canvas: `x_front(t) = x_0 + 2.400 px/s · t`. Partikel werden beim Durchgang kurz heller (+40 %, Gauss-Breite 60 px) und wechseln genau dann in ihren neuen Zustand: Treffer Grösse ×1,25, Helligkeit ×1,6; Nicht-Treffer α → 0,12 in 160 ms. Max. 3 gleichzeitige Fronten (schnelles Tippen).
- Die Linie unter dem Suchfeld (Verlauf weiss → grün → violett, 08) animiert, solange gesucht wird.
- Leeres Feld: alle Partikel zurück in 200 ms.
- **Calm:** keine Welle, Zustandswechsel 120 ms. **Off:** sofort.

### 9.10 Neue Lesson · `lesson` · overlay, P3

| t | Geschehen |
|---|---|
| 0 | **Pinker Blitz** (`lesson`) vom Ursprungs-Record zum Lesson-Knoten: Pfad per Mittelpunkt-Verschiebung (6 Rekursionen, Versatz 0,18 · Länge, ×0,55 pro Stufe), 2 Nebenäste; gezeichnet in 40 ms, flackert (neue Saat alle 50 ms) bis 250 ms, Bloom stark. |
| 0–120 | weicher Lichtschein um den Blitz (α 0,04 in `lesson`). |
| 60–400 | Knoten entzündet sich: Grösse 0 → 1,8 → 1 (`pop`), Helligkeit 3× → Lesson-Puls. |
| 60–760 | Ring breitet sich aus: Radius 0 → 160 px, 1 px `lesson`, Deckkraft 0,7 → 0. |
| 200 | Banner oben im Canvas mit der neuen Regel (Text-Scramble 300 ms), bleibt 6 s, Klick öffnet die Lesson. |

Liegen Ursprung oder Knoten ausserhalb der Ansicht (z. B. in einer Antwort-Form), schlägt der Blitz vom Bildschirmrand in Richtung des Knotens ein und ein Randpfeil zeigt ihn. Sound `lesson`. **Abbruch:** Banner bleibt, Effekte enden in 150 ms. **Calm:** statt Blitz eine pinke Linie, die in 300 ms einblendet; Ring und Banner. **Off:** Banner + Knoten-Hervorhebung.

### 9.11 Siegel um Mitternacht (Kristallisation) · `seal` · major, P3, `minIdleMs` 5.000 · 4.200 ms

| t | Geschehen |
|---|---|
| 0–300 | Die Punkte des Tages leuchten auf, alle anderen dimmen auf 30 %. |
| 300–1500 | Sog: Tagespunkte werden mit Preset `soft` zum Kristall-Zentrum gezogen (Mitte des Canvas, bzw. in Seals über dem Tages-Glyph), zusätzlich Wirbel-Kraft tangential (`ω = 2,4 rad/s`, abnehmend). |
| 1500–2100 | **Kristall:** bis zu 4.096 Repräsentanten rasten auf die Ecken und Kanten einer hexagonalen Doppelpyramide (Höhe 0,36, Radius 0,14; Punkte gleichmässig entlang der 18 Kanten, Rest als Glühen im Inneren); Kanten zeichnen sich als Linien (600 ms). Bloom-Spitze. |
| 2100–3000 | **Kettenglieder schmieden:** links das Glied des Vortags (Linien-Ellipse), das neue Glied materialisiert sich ineinandergreifend (Linie zeichnet sich in 500 ms), weisser Funke am Berührpunkt; darunter die ersten 8 Hex-Zeichen des Fingerprints in Mono (Scramble 400 ms). |
| 3000–4200 | Kristall löst sich: Partikel kehren gestaffelt nach aussen an ihren Platz zurück (`morph`); der Kristall schrumpft zu einem Punkt, der in Seals in den neuen Block einrastet bzw. in der Statuszeile verschwindet. |

Sound `seal`. Das Siegel ist ein Backend-Ereignis (06), die Animation nur dessen Sichtbarmachung. **Abbruch:** jede Eingabe → Rückkehr in 300 ms. **Calm:** Tagespunkte glühen 600 ms, Kettenglied-Symbol mit Hash blendet ein, 1.200 ms gesamt. **Off:** nur Statuszeile „Sealed · 2 Dec 2026 · 4f9a1c2e“.

### 9.12 Zeitstempel bestätigt · `timestamp` · overlay, P3 · 1.600 ms

| t | Geschehen |
|---|---|
| 0–280 | Ein dünner Lichtstrahl schiesst vom Block-Glyph (Seals) bzw. vom Siegel-Symbol der Statuszeile senkrecht nach oben aus dem Bild: Kern 2 px `--text`, Glühen 24 px (Gauss, α 0,25), Spitze wächst bis zur Oberkante. |
| 280–680 | Strahl hält, leichter Flimmer ±5 %. |
| 0–900 | Status springt per Split-Flap von „PENDING“ auf „CONFIRMED“ (max. 8 Flips pro Zeichen). |
| 680–1280 | Strahl blendet von unten nach oben aus. |

**Calm:** Strahl ohne Wachstum, 400 ms Fade; Status ohne Flap. **Off:** Status wechselt.

### 9.13 Proof exportieren · `proof` · major, P1 · 1.800 ms

| t | Geschehen |
|---|---|
| 0–300 | Der Eintrag wird herausgelöst: Sein Punkt hebt sich (3D: z + 0,2; 2D: Grösse ×2,5), andere dimmen auf 30 %. Aus dem Punkt entfaltet sich eine kleine Karte (DOM, 1-px-Rahmen, Auszug in Mono). |
| 300–900 | Die Karte **faltet sich**: oberes Drittel klappt (CSS 3D `rotateX` 0 → −180°, 300–600), unteres Drittel (600–900). |
| 900–1200 | Das Quadrat wird zum Siegel-Symbol (eigenes SVG: Ring mit 24 Hash-Strichen + Fingerprint-Kürzel). |
| 1200–1800 | Das Siegel fliegt auf einer Bogenbahn (Feder) in die Datei-Ablage: Richtung Activity-Icon oben rechts; Partikelspur aus 40 Funken. Danach Hinweis „proof.zip saved“ mit „Show in Finder“ (Text aus 08). |

**Abbruch:** sofort Endzustand. **Calm:** Karte blendet zum Siegel über, kein Flug. **Off:** nur Hinweis.

### 9.14 Ordner verschmelzen / Undo · `merge`, `undo` · major, P1

**Verschmelzen** (1.600 ms): 0–900 beide Partikelwolken bewegen sich zum gemeinsamen Schwerpunkt (Feder `soft`); sobald sich ihre Hüllkugeln berühren, entsteht ein **Hals** – Partikel nahe der Kontaktfläche (Abstand < 0,3 R) bekommen eine zusätzliche Brückenkraft zur Verbindungsachse, wie zwei Tropfen. 900–1600 die vereinte Wolke rastet in den neuen Slot (Layout der Form). Die zwei Labels überblenden zum neuen Namen (Scramble). **Undo** spult die letzte Animation sichtbar rückwärts (§8.4), 1,25× Tempo, Banner „Undone“. **Calm:** Wolken fahren ohne Hals in 600 ms zusammen. **Off:** Überblendung.

### 9.15 Panels, Menüs, Text-Scramble, Split-Flap, Zahlenrolle · `panels` · micro

- **Panels** gleiten mit Feder herein (Framer Motion `stiffness 380, damping 34, mass 1`, ζ ≈ 0,87; Weg 12 px + Opazität), Inhalte gestaffelt 14 ms.
- **Segment-Buttons:** weisse Füllung (`--active-bg`) gleitet zum gewählten Feld (`layoutId`, Feder 500/40).
- **Schalter:** springen mit Feder 700/30 (ζ ≈ 0,57, sichtbares Federn).
- **Linien zeichnen sich:** senkrechte Panel-Linien von oben nach unten in 420 ms, waagrechte von links nach rechts in 360 ms (Skalierung von 0 auf 1 mit kritisch gedämpfter Feder).
- **Text-Scramble:** Zeichensatz `ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#%&*+-/<>=`; Zeichen i löst sich bei `start + i · 18 ms + rand(0..60)` auf, vorher Wechsel alle 30 ms. Gegen Layout-Springen: Endtext unsichtbar im Fluss, Scramble als absolut positionierte Überlagerung mit `overflow:hidden` auf Endbreite. Kleinschreibung bleibt (zufällige Kleinbuchstaben bei kleingeschriebenem Ziel).
- **Split-Flap:** pro Ziffer eine Spalte; vom alten zum neuen Wert durch die Ziffernfolge, je Flip 45 ms (obere Hälfte `rotateX 0 → −90°`, untere `90° → 0`), Staffelung rechts nach links 30 ms; Wörter (CONFIRMED) laufen von zufälligem Startbuchstaben, max. 8 Flips pro Zeichen.
- **Zahlenrolle** (Odometer) für Zähler im Fliesstext: Ziffern rollen vertikal mit Feder, Dauer ≤ 700 ms.
- **Calm:** Scramble 50 % Dauer, Flap ohne 3D (direkte Ziffernwechsel), Linien 200 ms. **Off:** alles sofort bzw. 120 ms Fade.

### 9.16 Grosses Zitat · `quote` · overlay

Text weiss, Inter 500, Grösse `clamp(28px, 4.2vw, 64px)`, mittig über dem Canvas, typografische Anführungszeichen „“ (englisch “…”), max. 2 Zeilen, sonst Kürzung mit „…“. Erscheinen: Scramble 420 ms, Laufweite .12em → .02em (Feder); Halten ≥ 2.000 ms; Ausblenden 400 ms. Dahinter radialer Abdunkelungs-Verlauf (`--bg`, α 0,35, Radius 60 % der Breite), die Ansicht läuft weiter (Grundlage §9.3b, §9.4). **Calm:** Fade 200 ms. **Off:** statisch 2 s.

### 9.17 Suchlicht · `searchlight` · overlay

Vollbild-Pass vor dem Bloom: keilförmiger Kegel vom Apex 15 % über der Canvas-Oberkante (horizontal über dem Ziel) zur projizierten Begrenzungsellipse des Clusters. Intensität `0,12 · smoothstep(edge)` (10–15 %, Grundlage §9.3b), vertikaler Verlauf (oben 0,6×, unten am Cluster 1×), weicher Rand (Breite 8 % des Kegels), 2 % Korn gegen Banding, additiv in `--text`. Einblenden 500 ms, folgt dem Cluster mit Feder (k 40). Banner oben nennt, was gezeigt wird („Your AI is showing your thesis, last spring“). **Calm:** ohne Kameraneigung. **Off:** kein Kegel; Cluster wird hervorgehoben.

### 9.18 Wasserzeichen · `watermark`

Hinter Kreis-Ansichten (Chord, Clock, auch Wheel) steht die Wortmarke „cortex“ (aus 08) sehr gross (Höhe 0,9 × Canvas-Höhe) in `rgba(255,255,255,0.06)`, angeschnitten (Versatz nach links unten um 18 % der Breite), DOM/SVG unter dem Canvas-Layer (Canvas mit `alpha:false` → Wasserzeichen wird als Textur-Pass gezeichnet: SVG einmal in eine Textur gerastert). Einblenden 600 ms beim Morph in die Ansicht, Ausblenden 300 ms.

### 9.19 Glitch beim Ansichtswechsel · `glitch` · overlay · ≤ 250 ms

Bei Wechsel zwischen „grossen Ansichten“ (Form ↔ Antwort, oder Antwort-Familien Zeit ↔ Kreis ↔ Struktur) läuft über den Partikelbändern 0–220 ms ein feiner horizontaler Scanline-/Rausch-Effekt (§1.13), Intensität-Hüllkurve `sin(π t/220)`, 3–6 Bänder mit neuer Saat alle 40 ms. Nie auf DOM-Text. **Calm/Off:** aus.

### 9.20 Partikel-Bänder einlaufen · `bands`

In Folders und Ribbon (und Ridgeline): Jede Zeile läuft beim Laden von links nach rechts ein wie ein Signal (Grundlage §9.3b). Sichtbarkeitsgrenze `x_reveal(t) = W · (1 − e^{−t/260 ms})`, Zeilen-Stagger 18 ms; Partikel rechts der Grenze haben α 0; an der Front Helligkeitsspitze +60 % über 12 px. **Calm:** Fade-in je Zeile 200 ms. **Off:** sofort.

### 9.21 Zeit-Scrubbing · `scrub` · micro

Ziehen im Mini-Histogramm (unten rechts, 08) setzt `uTimeWindow`. Partikel mit `t` ausserhalb bekommen `HIDDEN` im Shader (kein Upload): Verschwinden = Schrumpfen auf 0 in 120 ms, Erscheinen = `pop`-Feder (0 → 1,3 → 1). Reaktion ≤ 1 Frame (nur Uniform). Doppelklick auf das Histogramm spielt einen **Zeitraffer**: Fensterende läuft mit 1 Monat/s durch die Zeit (Leertaste pausiert). Zählungen und Klartext folgen gedrosselt (500 ms). **Calm:** ohne Pop, Fade 120 ms. **Off:** sofort.

### 9.22 Leerlauf (Screensaver) · `idle` · major, P4

Nach 120 s ohne Eingabe bei sichtbarem Fenster: Die Kamera fliegt langsam durch das Gehirn (bzw. die aktuelle 3D-Form) an Hubs vorbei: Spline durch 8 Hubs (gewichteter Zufall nach Hub-Score, Saat pro Tag), 0,08 Einheiten/s, Blickziel mit Vorlauf. Alle 12 s erscheint ein **alter Gedanke** als Zitat (Stil §9.16, aber `--text-2`, 6 s): Record des Menschen (author human), älter als 90 Tage, nicht aus Spaces mit `ai_access = none` oder als sensibel/sealed markierten Kategorien (12 Grundlage), nicht redigiert; abschaltbar („Show old thoughts when idle“, Standard an). Jede Eingabe beendet es **sofort** (≤ 1 Frame), Kamera federt in 600 ms zum gespeicherten Zustand zurück. **Calm:** keine Flüge, Drehung 0,01 rad/s, Zitate faden. **Off:** kein Screensaver.

### 9.23 Fehler / Offline · `error` · micro

Kein rotes Popup: Die betroffene Linie (Statuszeile, Panel-Rand, Linie des betroffenen Bereichs) flackert wie ein Wackelkontakt: Deckkraft `[1; 0,2; 0,9; 0,1; 0,7; 1]` zu den Zeiten `[0; 40; 90; 150; 260; 420] ms`; Statuszeile zeigt den Grund in Mono (z. B. „OFFLINE · STAMP WAITS“). Wiederholt sich höchstens alle 10 s pro Quelle. Sound `error` (wenn Sound an). **Calm:** ein Einbruch auf 0,4 für 200 ms. **Off:** keine Animation.

### 9.24 Ankunft neuer Einträge (laufend) · `arrive` · micro

Neue Records im laufenden Betrieb (Record Live): Partikel erscheint am Quell-Ast/Slot mit Blitz (`NEW`, 3× → 1 in 300 ms) und kleinem Ring (40 px, 300 ms). Mehr als 20/s → nur Blitz ohne Ring. **Calm:** Blitz 1,5×. **Off:** Einblenden 120 ms.

---

## 10. Sound-Design (optional, Standard aus)

Alles synthetisch per Web Audio, keine Audiodateien. Master-Lautstärke 0–100 % → Gain −60 dB bis −18 dBFS (nie lauter), Limiter am Ende (`DynamicsCompressor`, Schwelle −20 dB, Ratio 12). Max. 6 gleichzeitige Stimmen, je Klang Ratenbegrenzung (Klick 12/s, Funken 30/s). Stumm, wenn das Fenster nicht im Fokus ist (Schalter).

| Klang | Synthese | Hüllkurve |
|---|---|---|
| `click` | Sinus 1.760 → 880 Hz in 40 ms + Rauschen-Tick (Hochpass 6 kHz, 8 ms) | A 2 ms, D 60 ms |
| `boot` | Sub-Puls 55 Hz (2× „lub-dub“), dann Rauschen durch Bandpass 400 → 4.000 Hz | 120 ms Puls, 700 ms Swoosh |
| `lesson` | Zwei Töne 880 + 1.318,5 Hz, gefilterter Sägezahn (Tiefpass 3 kHz) | 220 ms |
| `seal` | FM-Glocke: Träger 523,25 Hz, Modulator ×3,5, Index 2,2 → 0, + Sub 65 Hz | Abklingen 1,8 s |
| `recall` | Granulare Ticks pro Funke: 3 ms, Frequenz zufällig 2–4 kHz, −42 dB | je 3 ms |
| `timestamp` | Sinus-Sweep 220 → 1.760 Hz in 600 ms + Flap-Klicks (je 4 ms Rauschen) | 600 ms |
| `error` | Zwei Knister-Ticks (Rauschen 6 ms, 40 ms Abstand) | 50 ms |

---

## 11. Demo-Film-Aufnahmemodus (§9.3c)

### 11.1 Aufruf

`cortex demo film --aspect 9:16|16:9|both --out <dir> [--script <file>] [--seed <n>] [--offline]`. Voraussetzung: Demo-Akte (Grundlage §16) aktiv; mit echter Akte verweigert der Befehl die Aufnahme ohne `--allow-real-data`.

### 11.2 Bild

- App-Fenster fest **1440 × 900** logisch (@2x gerendert), Cursor ausgeblendet, 60 fps, Motion Full, Qualität fest Q5 (kein Regler).
- **9:16:** Ausgabe 1080 × 1920; App-Fenster mittig auf Schwarz, Breite 1000 px; für einzelne Einstellungen „Punch-in“: 9:16-Ausschnitt aus dem Canvas (aus 2x-Quelle, ≤ 1,07× Skalierung). **16:9:** 1920 × 1080, Fenster 1600 × 1000 mittig.
- Echtzeit-Aufnahme über ScreenCaptureKit des eigenen Fensters (`showsCursor = false`) → AVAssetWriter (HEVC 10-bit, 40 Mbit/s) über das Swift-Plugin; Frame-Zeitstempel werden geprüft, ein Take mit einem Frame > 16,7 ms gilt als ungültig (max. 3 Versuche).
- `--offline`: virtuelle Uhr (Init-Skript überschreibt `performance.now` und `requestAnimationFrame`; Director, GSAP, Framer Motion, Engine laufen exakt 16,667 ms pro Frame), jedes Frame wird per Snapshot erfasst → garantiert 60 fps, langsamer als Echtzeit.

### 11.3 Kinetic-Typografie und Schnitt

Im Stil der Referenz: grosse, weisse, fette Kinetic-Typografie mitten über der laufenden App (Inter 700, 120 px bei 9:16, 96 px bei 16:9, Laufweite −0,02em), **Wort für Wort auf den Beat geschnitten**, kurze Sätze, je Wort/Satzteil 0,5–1,5 s. Einblenden **hart ohne Fade**, leichter Scale-Punch 103 % → 100 % in 120 ms (kritisch gedämpft); Ausblenden hart. Zwischen den Wörtern wechselt die Ansicht hart auf den Beat (der Morph läuft, der Schnitt liegt auf dessen Chroma-Spitze). Texte und Zeitmarken kommen aus einer Konfigurationsdatei (`demo/film.yaml`, Format: `- at: 2.40  text: "your thoughts"  view: folders  frame: window|punch`), keine festen Fremdzitate. BPM-Raster optional (`bpm: 120`, Marken werden auf Achtel gerundet).

Standard-Schnittfolge (24 s, Grundlage §9.3c Reihenfolge):

| Zeit [s] | Ansicht / Ereignis | Rahmen |
|---|---|---|
| 0,0–2,0 | Boot → Anatomy | Fenster |
| 2,0–5,0 | Anatomy 3D, Turning, Slider kurz zu lens und zurück | Punch-in |
| 5,0–7,0 | Morph → Folders (Bänder laufen ein) | Fenster |
| 7,0–9,5 | Morph → Clock (Blocks, Watermark) | Punch-in |
| 9,5–12,0 | Morph → Chord | Fenster |
| 12,0–14,0 | Grosses Zitat einer KI-Anfrage + Recall-Funken | Fenster |
| 14,0–16,5 | Clusters 3D (2D → 3D) | Punch-in |
| 16,5–19,0 | Columns | Fenster |
| 19,0–22,0 | Ribbon | Punch-in |
| 22,0–24,0 | Ribbon zieht zurück, Wortmarke „cortex“ klein mittig | Fenster |

---

## 12. Testmodus `cortex demo <name>`

Jede Signature-Animation ist auslösbar: `boot, birth, morph, dimension, click, magnet, recall, answer, search, lesson, seal, timestamp, proof, merge, undo, panels, quote, searchlight, watermark, glitch, bands, scrub, idle, error, arrive, film`. Optionen: `--deterministic` (virtuelle Uhr, Saat 0xC0C7E), `--motion full|calm|off`, `--record <file.mov>`, `--json`. Ausgabe: Ablauf-Marken (`performance.mark`), Frame-Statistik (Median, p95, p99, max, verpasste Frames), Qualitätsstufe. Test-Hooks im Fenster nur mit `--test-hooks`: `window.__cortex.viz.{getState, getFrameStats, pick(x,y), readPositions(oids), waitForIdle, setSeed}`.

---

## Tests & Abnahme

Gemessen auf MacBook Air M1, 16 GB, Fenster 1440 × 900 @2x, Demo-Akte, sofern nicht anders angegeben.

1. **fps 10k:** Anatomy, Ruhe, 60 s → p95 Frame ≤ 16,7 ms, 0 verpasste Frames.
2. **fps 50k:** Clusters 3D mit Turning, 60 s → p95 ≤ 16,7 ms.
3. **fps 100k:** Anatomy 3D mit Links, Bloom, DOF → p95 ≤ 16,7 ms, < 1 % verpasste Frames (Grundlage §11.1).
4. **fps 200k:** Morph Grid → Clusters 3D → p99 ≤ 16,7 ms (Grundlage §9.3d).
5. **1 Mio Objekte:** LOD aktiv, Legende „1 dot ≈ w entries“ sichtbar, 60 fps, Zählungen in Klartext gleich der SQL-Zählung.
6. **120 Hz:** auf ProMotion-Gerät misst der Regler Periode 8,3 ms; p95 ≤ 8,3 ms bei 50k.
7. **Qualitätsregler:** künstliche GPU-Last → Stufen fallen in Reihenfolge Bloom → DOF → Partikel → Render-Skala; Bildrate bleibt ≥ 58 fps; Hochstufen frühestens nach 10 s.
8. **Backend-Gleichheit:** CPU-Referenz vs. WebGL2 vs. WebGPU, 1.000 Partikel, 240 Schritte → Abweichung ≤ 1e-4.
9. **Fallback-Kette:** ohne WebGPU → `webgl2-pingpong`; ohne `EXT_color_buffer_float` → `webgl2-tf`; ohne WebGL2 → `canvas2d` mit „Low power view“.
10. **Kontextverlust:** `WEBGL_lose_context.loseContext()` → Wiederaufbau < 1,5 s, Auswahl und Kamera unverändert.
11. **Morph-Korrektheit:** nach `morph.done` liegen 100 % der Partikel ≤ 0,5 px vom Ziel (Readback aller Positionen bei 10k).
12. **Morph-Dauer:** `cx:morph:done` zwischen 1.100 und 1.600 ms nach Start.
13. **Morph-Identität:** Tooltip eines beobachteten Punkts zeigt während des ganzen Morphs denselben Record.
14. **Umlenken:** zweiter Morph bei 500 ms → keine Geschwindigkeitssprünge > 20 % zwischen zwei Frames für 99 % der Partikel.
15. **Stagger:** Startzeit der Gruppen monoton nach Distanz zur Ursache, max. Delay ≤ 350 ms, Gruppenabstand 8–25 ms.
16. **Überschwingen:** Einzelpartikel-Test Preset `morph` → Überschwingen 3–5 %.
17. **ARRANGEMENT umkehrbar:** Slider 0 → 1 → 0 → Positionen nach Einschwingen identisch (≤ 0,5 px).
18. **Procrustes:** mittlere Weglänge Anatomy → lens mit Ausrichtung ≥ 30 % kürzer als ohne.
19. **2D ↔ 3D:** 2D → 3D → 2D → Bild pixelgleich zum Start (≤ 0,5 px), Dauer 1.400 ± 100 ms.
20. **Picking-Genauigkeit:** synthetisches Raster 100k Punkte, 1.000 zufällige Cursorpositionen auf Punktzentren → 100 % korrekt; GPU-Pick = CPU-Pick.
21. **Picking-Latenz:** Main-Thread-Zeit pro Hover < 2 ms bei 100k; Tooltip ≤ 2 Frames.
22. **Labels:** keine Überlappung zweier Labels in 50 zufälligen Kamerastellungen; Update ≤ 0,6 ms bei 500 Kandidaten.
23. **Hover-Pfad:** Tooltip verdeckt nie den Punkt (Rechteck-Test), Linie verbindet Punkt und Kästchen.
24. **Anatomy erkennbar:** Screenshot zeigt Grosshirn mit Windungen, Kleinhirn, Hirnstamm, langes Rückenmark, Nervenäste mit Körperform; unabhängiger Kritiker ≥ 8/10.
25. **Anatomy-Kapazität:** jede Region enthält genau so viele Kronen-Punkte wie ihr Ordner Objekte hat.
26. **Paletten:** Violet Nebula, Lava (mehrfarbige Krone, weissliches Mark mit Einsprengseln), Ocean (blau/türkis) per Screenshot geprüft; Paletten-Wechsel ohne Layout-Neuberechnung.
27. **Klartext-Zahlen:** für alle 8 Formen und 17 Antworten stimmt jede Zahl im Satz mit einer unabhängigen SQL-Abfrage überein.
28. **Klartext-Beispiele:** Clock, Chord, Columns und Calendar liefern Sätze exakt im Template-Wortlaut (z. B. „Written on N days, the longest run X days in a row, to <date>.“).
29. **Grenzfälle 0/1:** jede Form und Antwort mit 0 und 1 Objekt: kein Fehler in der Konsole, Leerzustand bzw. Einzelpunkt, kein NaN.
30. **Linked Highlighting:** Brush im Inset-Chart „EACH MONTH BY SPEAKER“ → passende Punkte im Gehirn leuchten ≤ 16 ms.
31. **Suche < 16 ms:** Tastendruck → erstes Frame mit neuem Highlight-Zustand ≤ 16 ms bei 100k.
32. `cortex demo boot` → Punkt, zwei Pulse, Zerplatzen bei 620 ms, Ansicht fertig ≤ 2.000 ms; Klick bricht in ≤ 180 ms ab.
33. `cortex demo birth` → Reihenfolge Mark → Stamm → Krone, Funken fliegen von Quell-Glyphen, Zähler exakt.
34. `cortex demo morph` → Schwärme, Chroma-Spitze 450–650 ms, Glitch ≤ 250 ms nur bei grossem Wechsel.
35. `cortex demo click` → Ring 220 px, Verdrängung, Rückfedern, Links leuchten nacheinander.
36. `cortex demo recall` → Zitat, Suchlicht, Funken entlang Links, Zähler „reading N entries“ = Anzahl Treffer, Zitat blendet nach 2 s aus.
37. `cortex demo lesson` → pinker Blitz, Ring, Banner mit Regel.
38. `cortex demo seal` → Kristall, Kettenglied mit Fingerprint-Kürzel, Rückkehr; gesamt 4.200 ± 200 ms.
39. `cortex demo timestamp` → Strahl nach oben, Split-Flap PENDING → CONFIRMED ≤ 900 ms.
40. `cortex demo proof` → Faltung, Siegel fliegt zur Ablage, Hinweis erscheint.
41. `cortex demo merge` und `cortex demo undo` → Tropfen-Verschmelzung; Undo spult sichtbar rückwärts und stellt Positionen ≤ 0,5 px wieder her.
42. `cortex demo scrub` → Partikel erscheinen/verschwinden in Datumsreihenfolge, Reaktion ≤ 1 Frame.
43. `cortex demo idle` → Kameraflug, altes Zitat; Tastendruck beendet ≤ 1 Frame; nie Zitate aus Spaces mit `ai_access = none`.
44. `cortex demo error` → Linie flackert nach Zeitreihe, Statuszeile nennt Grund, kein Popup.
45. **Director:** zwei gleichzeitige `major`-Anfragen → nie zwei grosse Sequenzen gleichzeitig (Marken-Auswertung); Warteschlange ≤ 8; TTL verwirft alte Lessons-Blitze.
46. **Reduced Motion:** macOS „Bewegung reduzieren“ an → Modus Off; Morph ist 240-ms-Überblendung, kein Funkeln, kein Screensaver, Partikel bewegen sich nicht (Positionsdifferenz zwischen Frames 0).
47. **Calm:** jede Signature-Animation in Calm ≤ 600 ms (Morph ≤ 900 ms), kein Chroma, kein Glitch.
48. **Sound:** Standard aus; eingeschaltet nie lauter als −18 dBFS (Pegelmessung), max. 6 Stimmen.
49. **Demo-Film:** `cortex demo film --aspect both` erzeugt 9:16 (1080 × 1920) und 16:9 (1920 × 1080), 60 fps, kein Frame > 16,7 ms bzw. `--offline` exakt 1.440 Frames für 24 s; Kinetic-Typo erscheint hart mit Scale-Punch 103 → 100 % in 120 ms an den Marken aus `film.yaml`; Kritiker ≥ 8/10.
50. **Speicher:** GPU-Speicher ≤ 160 MB bei 200k Partikeln; Worker ≤ 60 MB bei 1 Mio Objekten.
