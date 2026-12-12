# 08 – Design-System & Bildschirme

> Teil der CORTEX-Spezifikation. Baut auf `../CORTEX_Prompt.md` §9 (ohne Partikel-Engine) und §10 auf und ersetzt sie im Detail. Alles, was Partikel, Formen, ANSWERS-Darstellungen, Morphs, Boot, Geburt, Schockwellen, Suchlicht, Kristallisation und andere Animationen *im* Canvas betrifft, steht in `09_visualisierung_animation.md` und wird hier nur referenziert (Notation: **→ 09**). Datenfelder kommen aus `03_datenmodell.md` (→ 03), Siegel-Logik aus `06_siegel_sicherheit.md` (→ 06), MCP/CLI/Proxy aus `07_mcp_cli_proxy_technik.md` (→ 07), Superset-Logik aus `02_superset_funktionen.md` (→ 02).

---

## 0. Konventionen dieses Dokuments

- **Masseinheit:** Alle Masse sind CSS-Pixel bei 1× (`px`). Auf Retina wird automatisch verdoppelt; haarfeine Linien bleiben **1 CSS-px** (auf Retina also 2 physische Pixel). Ausnahme: Das Token `--hairline` darf auf Displays mit `devicePixelRatio ≥ 2` auf `0.5px` gesetzt werden, **nur** für die drei Zonen-Trennlinien und Tabellen-Zeilenlinien (siehe §2.6). Alle anderen Linien bleiben 1px.
- **Raster:** Alle Abstände, Höhen und Breiten sind Vielfache von 4 px. Erlaubte Ausnahmen: 1 px (Linien), 2 px (Innenabstände von Boxed Labels, Fokus-Offset), 6 px (Farbpunkte, Schalter-Knopf-Abstand) und Schriftgrössen. Jede weitere Ausnahme muss im Code mit `/* grid-exception: Grund */` kommentiert werden.
- **UI-Texte** stehen wörtlich in `„…“` oder in `Code`-Schrift und sind **Englisch**. Sie werden exakt so gebaut (Gross-/Kleinschreibung, Satzzeichen, typografische Apostrophe `’`, Ellipse `…` als ein Zeichen, Mittelpunkt `·` mit je einem Leerzeichen davor und danach).
- **Platzhalter** in UI-Texten: `{count}`, `{name}`, `{date}`, `{space}` usw. – werden über ICU MessageFormat befüllt (§9).
- **Zustände:** Jede Komponente nennt `default`, `hover`, `active` (gedrückt), `focus` (nur `:focus-visible`), `selected`/`on`, `disabled`, `loading`, `empty`, `error`, soweit sinnvoll. Ein nicht genannter Zustand heisst: sieht aus wie `default`.
- **Tastatur:** `⌘` = Command, `⌥` = Option, `⇧` = Shift, `⌃` = Control. Unter Windows/Linux (spätere Ziele) wird `⌘` zu `Ctrl`, `⌥` zu `Alt`.
- **Wortmarke:** Immer „cortex“, kleingeschrieben. Im Fliesstext der Spec heisst das Produkt CORTEX.

---

## 1. Gestaltungsregeln (verbindlich, vor jedem Pixel anwenden)

1. **Schwarz ist die Fläche.** Hintergrund und alle Panels sind `#000000` (im Standard-Theme). Panels werden **nur** durch 1-px-Linien getrennt, nie durch Flächen, Schatten oder Unschärfe. Kein `box-shadow`, kein `backdrop-filter`, kein Verlauf als Fläche (einzige erlaubte Verläufe: die Suchlinie §3.8, das Suchlicht → 09, der Boot-Vignette-Effekt → 09).
2. **Farbe kommt nur aus den Daten.** Bedienelemente sind Weiss/Grau auf Schwarz. Farbe erscheint nur dort, wo sie Daten trägt: Space-Punkte, Partikel, Lesson-Pink, Siegel-Rot bei gebrochener Kette, Grün nur für „verifiziert/bestätigt“. Ein Button ist nie violett.
3. **Eckig.** `border-radius: 0` überall. Einzige runde Formen: Datenpunkte (Partikel, Space-Punkte 6 px, Mini-Netzwerk-Punkte), das Siegel-Symbol und der Aufnahme-Punkt in Meetings.
4. **Winzig, aber lesbar.** UI-Text 11 px, Labels 9,5 px VERSAL mit `letter-spacing: .08em`. Alles, was man lesen *muss*, erreicht mindestens 4,5 : 1 Kontrast (§2.1, §8.2).
5. **Keine Emojis, keine Illustrationen, keine Maskottchen, keine Stock-Icons.** Eigene Icons im 12-px-Raster mit 1-px-Strich (§2.9). Emojis im *Inhalt* des Menschen werden selbstverständlich dargestellt.
6. **Ein aktiver Zustand = weiss gefüllt.** Aktive Segment-Buttons, eingeschaltete Schalter und primäre Buttons sind weiss mit schwarzer Schrift. Sonst gibt es keine Füllungen.
7. **Jede Bewegung hat einen Grund** und folgt den Bewegungs-Tokens (§2.8). UI-Elemente bewegen sich über Federn, nie linear.
8. **Kein Zustand bleibt ungestaltet.** Leer, Laden, Fehler, Offline, sehr viele Daten, sehr lange Texte, fremde Schriften: Jede Ansicht in §5 hat dafür eine konkrete Lösung.
9. **Kein grauer Platzhalter-Look.** Ladezustände nutzen nie graue Skelett-Kästen, sondern die Lade-Linie (§3.25) und gestaffeltes Einblenden echter Zeilen.
10. **Zahlen sind immer `tabular-nums`**, IDs, Hashes, Sequenznummern, Statuszeilen und Zeitstempel in JetBrains Mono.

---

## 2. Design-Tokens

### 2.1 Vollständiger Token-Block (Standard-Theme „Original“, Palette „Default“)

Datei: `app/src/design/tokens.css`. Die bestehende Datei wird auf diesen Stand erweitert; vorhandene Token-Namen (`--bg`, `--line`, `--text-2`, `--sidebar-w` …) bleiben unverändert erhalten.

```css
:root,
:root[data-theme="original"] {
  color-scheme: dark;

  /* ---------- Flächen ---------- */
  --bg:               #000000;
  --panel:            #000000;              /* Panels nur durch Linien getrennt */
  --panel-raised:     #000000;              /* Popover, Menüs: ebenfalls schwarz, Rahmen --line-strong */
  --scrim:            rgba(0, 0, 0, 0.72);  /* hinter Modals und Command Palette */
  --hover-bg:         rgba(255, 255, 255, 0.06);
  --press-bg:         rgba(255, 255, 255, 0.10);
  --selected-bg:      rgba(255, 255, 255, 0.08);
  --row-stripe:       transparent;          /* keine Zebra-Streifen */

  /* ---------- Linien ---------- */
  --hairline:         1px;                  /* darf auf DPR>=2 auf 0.5px (nur Zonen + Tabellen) */
  --line:             rgba(255, 255, 255, 0.14);  /* Zonen-Trenner, Panel-Ränder (dekorativ) */
  --line-soft:        rgba(255, 255, 255, 0.08);  /* Tabellen-Zeilenlinien */
  --line-strong:      rgba(255, 255, 255, 0.35);  /* Popover-Rahmen, Hover-Rahmen */
  --line-control:     rgba(255, 255, 255, 0.38);  /* Rahmen bedienbarer Elemente, 3.39:1 */
  --line-focus:       #FFFFFF;

  /* ---------- Text ---------- */
  --text:             #FFFFFF;                    /* 21:1  */
  --text-2:           rgba(255, 255, 255, 0.62);  /* 7.84:1 Sekundärtext */
  --text-label:       rgba(255, 255, 255, 0.48);  /* 4.89:1 Versal-Labels, Hilfetexte, Platzhalter */
  --text-3:           rgba(255, 255, 255, 0.38);  /* 3.39:1 NUR disabled, Achsen-Ticks, Wasserzeichen-nahe Deko */
  --text-inverse:     #000000;
  --active-bg:        #FFFFFF;
  --active-fg:        #000000;

  /* ---------- Semantik (sparsam, gilt als Daten-Farbe) ---------- */
  --lesson:           #FF3B6B;   /* Lessons, pulsiert → 09 */
  --danger:           #FF3B6B;   /* gebrochene Kette, Forget-Bestätigung, Aufnahme-Punkt */
  --ok:               #4CFF9A;   /* verifiziert, CONFIRMED – nie für Buttons */
  --human:            #FFFFFF;   /* Authorship: Mensch */
  --machine:          #7B5CFF;   /* Authorship: Maschine */
  --quoted:           #8A8A94;   /* Authorship: Zitat/Fremd */
  --unsorted:         #8A8A94;   /* NOT IN A SPACE */
  --data-dim:         rgba(255, 255, 255, 0.22);  /* inaktive Partikelbänder, gedimmte Punkte */
  --watermark:        rgba(255, 255, 255, 0.06);  /* Wortmarke hinter Kreis-Ansichten */
  --spotlight-max:    0.15;                       /* Suchlicht-Deckkraft → 09 */
  --search-gradient:  linear-gradient(90deg, #FFFFFF 0%, #4CFF9A 50%, #7B5CFF 100%);

  /* ---------- Space-Farben (Grundlage §9.2, Namen fix) ---------- */
  --violet:     #7B5CFF;
  --lilac:      #B266FF;
  --magenta:    #FF4FD8;
  --pale:       #E6E6F0;
  --periwinkle: #9A8CFF;
  --green:      #4CFF9A;
  --pink:       #FF6B9E;

  /* ---------- Daten-Palette (aktive Palette, 12 Farben) ---------- */
  --data-0:  #7B5CFF;  --data-1:  #FF4FD8;  --data-2:  #E6E6F0;
  --data-3:  #B266FF;  --data-4:  #4CFF9A;  --data-5:  #FF6B9E;
  --data-6:  #9A8CFF;  --data-7:  #D23BA8;  --data-8:  #C9B8FF;
  --data-9:  #FFB3E6;  --data-10: #E68AFF;  --data-11: #A3FFD0;

  /* ---------- Partikel-Darstellung (gelesen von → 09) ---------- */
  --particle-blend:   additive;   /* additive | normal */
  --glow-strength:    1;          /* 0..1.5, Drawer-Slider GLOW */
  --grain-strength:   0.03;       /* Film-Korn, 0 = aus */

  /* ---------- Schrift ---------- */
  --font-ui:   "Inter", "Helvetica Neue", Helvetica, Arial, "PingFang SC", "Hiragino Sans",
               "Apple SD Gothic Neo", "Geeza Pro", sans-serif;
  --font-mono: "JetBrains Mono", ui-monospace, "SF Mono", Menlo, monospace;

  --fs-micro:   8px;    --lh-micro:   10px;   /* Histogramm-Ticks, Achsen */
  --fs-label:   9.5px;  --lh-label:   12px;   /* VERSAL-Labels, ls .08em, 500 */
  --fs-mono-s:  9.5px;  --lh-mono-s:  12px;   /* Status, Zähler, IDs in Tabellen */
  --fs-mono:    10px;   --lh-mono:    14px;   /* Ledger, Hashes */
  --fs-ctl:     10px;   --lh-ctl:     20px;   /* Segment-Buttons, Dropdowns im lens */
  --fs-ui:      11px;   --lh-ui:      16px;   /* Standard-UI */
  --fs-ui-l:    12px;   --lh-ui-l:    18px;   /* Chat, Detail-Body, Tabellen-Hauptspalte */
  --fs-body:    13px;   --lh-body:    20px;   /* Reader, Journal, Modals */
  --fs-edit:    14px;   --lh-edit:    24px;   /* Write-Editor */
  --fs-title-s: 15px;   --lh-title-s: 20px;   /* Note-Titel in Listen, Modal-Titel, 600 */
  --fs-title:   18px;   --lh-title:   24px;   /* Note-Titel Detail, Seitentitel, 600 */
  --fs-display: 28px;   --lh-display: 32px;   /* grosse Kennzahlen (Today), 500 */
  --fs-quote:   44px;   --lh-quote:   52px;   /* grosses KI-Zitat über dem Canvas, 400 */
  --ls-label:   0.08em;
  --ls-ctl:     0.02em;
  --ls-title:   -0.01em;
  --ls-display: -0.02em;
  --fw-regular: 400;
  --fw-medium:  500;
  --fw-semi:    600;

  /* ---------- Abstände (4-px-Raster) ---------- */
  --s-0:  0px;
  --s-1:  4px;
  --s-2:  8px;
  --s-3:  12px;
  --s-4:  16px;
  --s-5:  20px;
  --s-6:  24px;
  --s-8:  32px;
  --s-10: 40px;
  --s-12: 48px;
  --s-16: 64px;
  --s-20: 80px;

  /* ---------- Steuer-Höhen ---------- */
  --h-chip:    14px;   /* Quellen-Chips, Badges */
  --h-xs:      18px;   /* Tabellenzeilen dicht, Kontextmenü-Zeilen dicht */
  --h-s:       20px;   /* Segment-Buttons, Schalter-Zeilen, Dropdowns im lens */
  --h-m:       24px;   /* Inputs, Buttons, Section-Header */
  --h-l:       28px;   /* Buttons auf Seiten, Palette-Zeilen, Tabellenzeilen */
  --h-xl:      32px;   /* Toolbars, Toasts, Filterleisten */
  --h-xxl:     44px;   /* Command-Palette-Eingabe, Schnellerfassung */
  --target-min: 24px;  /* minimale Trefferfläche/-abstand (WCAG 2.5.8) */

  /* ---------- Layout ---------- */
  --titlebar-h:   28px;   /* native macOS-Titelleiste (Ampel-Knöpfe), schwarz, siehe §4.1 */
  --sidebar-w:    200px;  /* Zone A */
  --sidebar-rail: 48px;   /* Zone A eingeklappt */
  --lens-w:       164px;  /* Zone B (150–170 laut Grundlage) */
  --detail-w:     268px;  /* Zone D */
  --ai-w:         300px;  /* Zone D2 */
  --drawer-w:     240px;  /* rechter Einstellungs-Drawer */
  --page-pad:     24px;   /* Innenabstand der Seiten-Ansichten in Zone C */
  --page-max:     1040px; /* maximale Inhaltsbreite von Seiten */
  --minimap-w:    180px;  /* Mini-Netzwerk */
  --minimap-h:    120px;
  --histo-w:      240px;  /* Mini-Histogramm unten rechts im Canvas */
  --histo-h:      40px;

  /* ---------- Radius ---------- */
  --radius: 0;

  /* ---------- Z-Ebenen ---------- */
  --z-watermark:   0;
  --z-canvas:      1;
  --z-page:        5;     /* Seiten-Ansicht über dem gedimmten Canvas */
  --z-labels:      10;    /* Boxed Labels, Achsen */
  --z-hover:       20;    /* Hover-Pfad + Canvas-Tooltip */
  --z-quote:       30;    /* grosses Zitat */
  --z-banner:      40;    /* KI-Banner mit Undo, Status oben */
  --z-lens:        50;    /* Zone B schwebend */
  --z-overlay-zone:60;    /* D/D2/A als Overlay bei kleinen Fenstern */
  --z-drawer:      70;
  --z-popover:     80;    /* Dropdown-Listen, Kontextmenüs */
  --z-tooltip:     90;
  --z-palette:     100;
  --z-modal:       110;
  --z-toast:       120;
  --z-boot:        200;   /* Boot-Sequenz → 09 */
  --z-lock:        300;   /* Touch-ID-Sperrbildschirm */

  /* ---------- Bewegung ---------- */
  --ease:          cubic-bezier(.22, .61, .36, 1);   /* Grundlage */
  --ease-exit:     cubic-bezier(.55, .06, .68, .19);
  --ease-linear:   linear;                          /* nur Fortschritt/Lade-Linie */
  --t-instant:     80ms;    /* Farbwechsel bei Hover */
  --t-ui:          180ms;   /* Grundlage: UI */
  --t-panel:       260ms;   /* Panels, Drawer, Sections (Fallback ohne Feder) */
  --t-banner:      320ms;
  --t-morph:       1200ms;  /* Grundlage: Morphs → 09 */
  --t-morph-max:   1500ms;
  --stagger:       12ms;    /* 8–25 ms erlaubt */
  --t-tooltip-ui:  500ms;   /* Verzögerung UI-Tooltip */
  --t-tooltip-cv:  60ms;    /* Verzögerung Canvas-Tooltip */
  --t-toast:       5000ms;
  --t-banner-life: 12000ms;
}
```

Die Federn sind JavaScript-Tokens (`app/src/design/motion.ts`), weil CSS keine Federn kennt:

```ts
export const spring = {
  ui:      { type: "spring", stiffness: 520, damping: 38, mass: 1 },   // Hover-Grössen, Chips
  segment: { type: "spring", stiffness: 600, damping: 40, mass: 1 },   // weisse Füllung gleitet
  toggle:  { type: "spring", stiffness: 700, damping: 30, mass: 0.8 }, // Schalter springt mit Überschwingen
  panel:   { type: "spring", stiffness: 380, damping: 34, mass: 1 },   // Drawer, Detail, Your AI, lens
  section: { type: "spring", stiffness: 420, damping: 40, mass: 1 },   // Einklappen
  banner:  { type: "spring", stiffness: 460, damping: 32, mass: 1 },
} as const;
export const motionScale = { full: 1, calm: 0.6, off: 0 } as const;
```

Regeln für Bewegungsmodi (Schalter **MOTION: Full / Calm / Off** im Drawer, §3.22):
- **Full:** alle Federn wie oben, Text-Scramble und Split-Flap aktiv (→ 09).
- **Calm:** Federn mit `damping × 1.6` (kein Überschwingen), Dauer-Tokens × 0,6, kein Text-Scramble, Zähler blenden statt zu rollen, Partikel-Effekte nach → 09.
- **Off:** nur Überblendungen (`opacity`, 120 ms, `--ease`), keine Positionsbewegung. Wird automatisch gewählt, wenn macOS „Bewegung reduzieren“ an ist, solange der Mensch im Drawer nichts anderes gewählt hat. Die Wahl wird in `settings.ui.motion` gespeichert.

### 2.2 Themes (6)

Die sechs Themes heissen in der UI: **Original** (Standard, reines Schwarz), **Graphite**, **Pine**, **Ember**, **Paper**, **High Contrast**. (Abgleich mit der Grundlage §10.12d: „Black“ heisst in der UI jetzt „Original“; die dort beispielhaft genannten Night Blue und Sepia werden durch Pine und Ember ersetzt, siehe offene Punkte.) Themes ändern nur Flächen-, Linien- und Texttokens sowie die Partikel-Mischung. Struktur, Masse und Schriften bleiben gleich. Umschalten per `document.documentElement.dataset.theme = "original|graphite|pine|ember|paper|high-contrast"`. Gespeichert in `settings.ui.theme`. Übergang beim Wechsel: 240 ms Überblendung aller Farb-Tokens, der Canvas blendet in derselben Zeit (→ 09). Paletten bleiben pro Theme gleich, ausser bei Paper (Ink-Variante, §2.3.3).

| Token | Original | Graphite | Pine | Ember | Paper | High Contrast |
|---|---|---|---|---|---|---|
| `--bg` / `--panel` | `#000000` | `#111113` | `#06100C` | `#170A07` | `#F4F2EC` | `#000000` |
| `--text` | `#FFFFFF` | `#FFFFFF` | `#E8F2EC` | `#F6E7DF` | `#0B0B0C` | `#FFFFFF` |
| `--text-2` | `rgba(255,255,255,.62)` | `rgba(255,255,255,.64)` | `rgba(232,242,236,.64)` | `rgba(246,231,223,.64)` | `rgba(11,11,12,.70)` | `rgba(255,255,255,.88)` |
| `--text-label` | `rgba(255,255,255,.48)` | `rgba(255,255,255,.52)` | `rgba(232,242,236,.52)` | `rgba(246,231,223,.52)` | `rgba(11,11,12,.60)` | `rgba(255,255,255,.80)` |
| `--text-3` | `rgba(255,255,255,.38)` | `rgba(255,255,255,.40)` | `rgba(232,242,236,.42)` | `rgba(246,231,223,.42)` | `rgba(11,11,12,.42)` | `rgba(255,255,255,.62)` |
| `--line` | `rgba(255,255,255,.14)` | `rgba(255,255,255,.14)` | `rgba(200,240,220,.15)` | `rgba(255,214,196,.15)` | `rgba(11,11,12,.16)` | `rgba(255,255,255,.60)` |
| `--line-soft` | `rgba(255,255,255,.08)` | `rgba(255,255,255,.08)` | `rgba(200,240,220,.09)` | `rgba(255,214,196,.09)` | `rgba(11,11,12,.09)` | `rgba(255,255,255,.40)` |
| `--line-strong` | `rgba(255,255,255,.35)` | `rgba(255,255,255,.36)` | `rgba(220,245,232,.38)` | `rgba(255,224,210,.38)` | `rgba(11,11,12,.42)` | `#FFFFFF` |
| `--line-control` | `rgba(255,255,255,.38)` | `rgba(255,255,255,.40)` | `rgba(220,245,232,.42)` | `rgba(255,224,210,.42)` | `rgba(11,11,12,.48)` | `#FFFFFF` |
| `--hover-bg` | `rgba(255,255,255,.06)` | `rgba(255,255,255,.06)` | `rgba(200,240,220,.06)` | `rgba(255,214,196,.06)` | `rgba(11,11,12,.05)` | `rgba(255,255,255,.16)` |
| `--active-bg` / `--active-fg` | `#FFF` / `#000` | `#FFF` / `#111113` | `#E8F2EC` / `#06100C` | `#F6E7DF` / `#170A07` | `#0B0B0C` / `#F4F2EC` | `#FFF` / `#000` |
| `--watermark` | `rgba(255,255,255,.06)` | `rgba(255,255,255,.06)` | `rgba(200,240,220,.06)` | `rgba(255,214,196,.06)` | `rgba(11,11,12,.06)` | `rgba(255,255,255,.10)` |
| `--particle-blend` | additive | additive | additive | additive | normal | normal |
| `--glow-strength` (Start) | 1 | 0,9 | 0,9 | 0,8 | 0 | 0 |
| `color-scheme` | dark | dark | dark | dark | light | dark |
| Fokusring | 1px | 1px | 1px | 1px | 1px | **2px** |

Charakter: **Pine** ist ein fast schwarzes Tannengrün (Linien und Text leicht grünlich-weiss), **Ember** färbt den Hintergrund dunkel-braunrot wie glimmende Kohle (Linien warm-weiss); beide bleiben so dunkel, dass die Partikel wie auf Schwarz leuchten.

Geprüfte Kontraste (WCAG, gemessen gegen `--bg`): `--text` Original 21 : 1, Graphite 18,9 : 1, Pine 16,9 : 1, Ember 16,1 : 1, Paper 17,6 : 1. `--text-label`: Original 4,89, Graphite 5,69, Pine 5,13, Ember 4,89 : 1. Jede Datenpalette erreicht auf Pine und Ember ≥ 3,8 : 1. `--text-label` muss in jedem Theme ≥ 4,5 : 1 erreichen; ein Unit-Test (`tokens.contrast.test.ts`) rechnet jede Kombination nach und schlägt fehl, wenn eine Text-Paarung unter 4,5 : 1 (bzw. `--line-control` unter 3 : 1) fällt. High Contrast muss für `--text-2` ≥ 7 : 1 erreichen.

Besonderheiten:
- **Paper:** Partikel normal (nicht additiv) gemischt, kein Bloom, Ink-Palette (§2.3.3). Die Suchlinie behält ihren Verlauf, Weiss wird dabei durch `#0B0B0C` ersetzt.
- **High Contrast:** alle Zonen-Linien Weiss 60 %, Fokusring 2px, `--text-3` wird nicht für Text verwendet (Disabled wird zusätzlich durchgestrichen dargestellt), Glow aus, Film-Korn aus.
- Folgt das System (macOS „Erscheinungsbild: Automatisch“), schaltet CORTEX **nicht** automatisch um. Option in Settings → Appearance: „Follow system: Original in dark mode, Paper in light mode“ (Standard aus).

### 2.3 Paletten (7 × 12 Datenfarben)

#### 2.3.1 Werte

Die sieben Paletten heissen in der UI (in dieser Reihenfolge im VIEW-Drawer): **Default**, **Lava**, **Ocean**, **Forest**, **Aurora**, **Mono**, **Sunset**. „Default“ ist die violette Nebel-Palette der Grundlage (dort „Violet Nebula“; der interne Schlüssel bleibt `violet-nebula`, damit gespeicherte Einstellungen gültig bleiben). Die Reihenfolge der Farben ist die **Vergabe-Reihenfolge**: Gruppe 1 bekommt Index 0 usw. (Ausnahme: Nachbarschafts-Regel §2.3.2). In „Default“ entsprechen Index 0–6 exakt den sieben Space-Farben der Grundlage.

| # | Default | Lava | Ocean | Forest | Aurora | Mono | Sunset |
|---|---|---|---|---|---|---|---|
| 0 | `#7B5CFF` violet | `#FF5A36` orange | `#2EC5FF` | `#4CFF9A` | `#4CFF9A` | `#FFFFFF` | `#FF7A1A` |
| 1 | `#FF4FD8` magenta | `#FFC857` yellow | `#3D5AFE` | `#FFB14F` | `#7B5CFF` | `#9E9E9E` | `#FFD9A8` |
| 2 | `#E6E6F0` pale | `#E0218A` pink | `#A6F0FF` | `#2EC9A0` | `#2EE6D6` | `#D0D0D0` | `#FF3D2E` |
| 3 | `#B266FF` lilac | `#2EE6D6` turquoise | `#00E0B8` | `#F2E8C9` | `#FF4FD8` | `#727272` | `#FFB000` |
| 4 | `#4CFF9A` green | `#D4243F` red | `#7B9BFF` | `#C7F25C` | `#B8FF6A` | `#EDEDED` | `#D94F70` |
| 5 | `#FF6B9E` pink | `#C77DFF` violet | `#E6F4FF` | `#7FD6FF` | `#9A8CFF` | `#8A8A8A` | `#FF6F91` |
| 6 | `#9A8CFF` periwinkle | `#FFA23A` amber | `#0091D5` | `#D9774A` | `#E6E6F0` | `#B0B0B0` | `#FFF4E0` |
| 7 | `#D23BA8` | `#FF7AB8` | `#5CFFE1` | `#A8E6CF` | `#00B3FF` | `#5E5E5E` | `#E85D04` |
| 8 | `#C9B8FF` | `#FFF1D6` | `#9A8CFF` | `#9A8CFF` | `#FF9EE5` | `#C0C0C0` | `#C9A3FF` |
| 9 | `#FFB3E6` | `#FF8C69` | `#2A9D8F` | `#E3D26F` | `#5CFFC8` | `#686868` | `#B5651D` |
| 10 | `#E68AFF` | `#1FB5C9` | `#8FB8DE` | `#3FB950` | `#C27BFF` | `#E0E0E0` | `#FFE14D` |
| 11 | `#A3FFD0` | `#FFE0A3` | `#C4B5FF` | `#FF8FA3` | `#D8FFB0` | `#F7F7F7` | `#FF9E80` |

Messwerte (CIEDE2000, sRGB → Lab D65, gerechnet mit dem Prüfskript `app/src/design/palettes.check.ts`): kleinster Abstand zweier Farben derselben Palette – Default 9,8 · Lava 9,7 · Ocean 8,0 · Forest 13,4 · Aurora 8,4 · Sunset 8,3. Unter den ersten sechs Farben (dem typischen Fall mit bis zu sechs Gruppen): Lava 18,0, Forest 15,7, Default 15,3. Kleinster Kontrast einer Datenfarbe gegen `#000000`: 4,06 : 1 (Lava `#D4243F`); alle Farben ≥ 3 : 1 (WCAG 1.4.11 für Grafik). Mono ist bewusst nur über Helligkeit unterscheidbar und nutzt die Form-Regel unten.

`--data-0 … --data-11` werden beim Palettenwechsel am `:root` gesetzt (`data-palette="violet-nebula|lava|ocean|forest|aurora|mono|sunset"`). Das Partikel-System liest dieselben Werte über `getComputedStyle` einmal pro Wechsel in eine Uniform-Textur (→ 09). Wechsel-Animation: Farben blenden pro Punkt mit Stagger in 600 ms über (→ 09); UI-Punkte (Sidebar, SPACES) blenden 240 ms.

#### 2.3.2 Regeln für Nachbarschafts-Kontrast (verbindlich)

1. **Feste Zuordnung zuerst:** Spaces behalten ihre gespeicherte Farbe (`spaces.color`), solange der Mensch die Palette „Default“ nutzt. In anderen Paletten wird die Space-Farbe über ihren Index gemappt (`spaces.sort` → Index), damit „Business“ in jeder Palette denselben Index trägt.
2. **Vergabe für Gruppen ohne feste Farbe** (Ordner, Projekte, Kinds, Cluster): Der Layout-Worker liefert neben den Positionen einen **Nachbarschaftsgraphen** (zwei Gruppen sind Nachbarn, wenn sich ihre Hüllen auf < 24 px Bildschirmabstand nähern oder sie in Balken/Säulen/Streams direkt aufeinanderliegen). Farben werden dann per Greedy-Graphfärbung vergeben: Gruppen absteigend nach Grösse; jede bekommt die erste Farbe der Vergabe-Reihenfolge, deren CIEDE2000-Abstand zu **allen** bereits gefärbten Nachbarn ≥ 20 ist. Gibt es keine, die mit dem grössten minimalen Abstand.
3. **Mindestwerte:** Direkt benachbarte Gruppen ΔE ≥ 20 (Ziel), nie < 12. Zwei beliebige Farben einer Palette ≥ 8. Ein Test erzeugt 200 zufällige Nachbarschaftsgraphen mit 2–12 Gruppen und prüft die Regel für jede Palette ausser Mono.
4. **Mehr als 12 Gruppen:** Die 12 grössten Gruppen bekommen eigene Farben, alle weiteren werden in der Legende als „{count} more“ zusammengefasst und in `--data-dim` gezeichnet, es sei denn MERGE AND FOLD (→ lens) ist aus und der Mensch erzwingt „Distinct colours“: dann zweite Runde mit denselben 12 Farben, Helligkeit in OKLCH um −0,14 L verschoben (nie unter 3 : 1 gegen Hintergrund).
5. **Mono:** maximal 6 Helligkeitsstufen gelten als unterscheidbar. Gruppen 7–12 bekommen dieselben Stufen, aber hohle Sprites (Ring statt Scheibe, → 09) und in Legenden einen hohlen Punkt.
6. **Reservierte Farben:** `--lesson` (`#FF3B6B`) wird in keiner Palette für Gruppen verwendet. Kommt eine Palettenfarbe ihr näher als ΔE 15 (Default `#FF6B9E` 10,7, Lava `#D4243F` 12,5, Lava `#E0218A` 13,9, Forest `#FF8FA3` 14,8, Sunset `#FF3D2E`), werden Lessons **immer** zusätzlich durch Puls und Kreuz-Sprite markiert (→ 09), damit sie nie nur über Farbe unterscheidbar sind.
7. **Farbe ist nie die einzige Information:** Jede farbige Gruppe hat entweder ein Label, eine Legende mit Namen oder einen Tooltip. Für Farbfehlsichtige gibt es in Settings → Appearance „Colour-blind safe colours“ (ersetzt die aktive Palette durch eine feste 8-Farben-Reihe nach Okabe-Ito-Prinzip – `#E69F00 #56B4E9 #009E73 #F0E442 #0072B2 #D55E00 #CC79A7 #FFFFFF` – plus hohle Sprites ab Gruppe 9, und verdoppelt Legenden-Labels).

#### 2.3.3 Ink-Variante für helle Themes (Paper)

Auf hellem Hintergrund werden alle Datenfarben in OKLCH bei gleicher Buntheit und gleichem Farbton so lange in L abgesenkt (Schritt 0,01), bis sie ≥ 3,2 : 1 gegen `--bg` erreichen. Referenzwerte für Default auf Paper (`#F4F2EC`), die der Test exakt nachrechnen muss:

`#7B5CFF #E937C4 #84848D #AC5FF8 #009C3D #E25186 #8576E7 #D23BA8 #8E7DC0 #B56F9F #BB61D3 #39976D`

Lava auf Paper:

`#F04C27 #B07C00 #E0218A #009588 #D4243F #AE64E3 #C87000 #D85796 #92856D #D56644 #0092A6 #9E8147`

Forest auf Paper:

`#009C3D #BF7500 #009973 #8F866A #6C9000 #3690B6 #CB6B3E #54907B #8576E7 #978617 #139C33 #CE6479`

#### 2.3.4 Zwei gleichwertige Vorzeige-Paletten: Default und Lava

Default ist die Standard-Palette beim ersten Start. **Lava** ist gleichrangig ausgearbeitet und ist der zweite Hauptlook (Gelb, Orange, Rot, Pink, Türkis, Violett auf Schwarz). Beide werden in Demo-Film, Screenshots, Onboarding-Vorschau und visuellen Regressionstests gleich behandelt: Jede Hauptansicht hat ein Referenzbild in beiden Paletten (`tests/visual/<view>.default.png`, `…lava.png`).

| Eigenschaft | Default | Lava |
|---|---|---|
| Charakter | kühl, nebelig, violett-magenta Krone, weisse Stränge | heiss, glühend, gelb-orange Kern, pink-rote Ränder, türkise Gegenakzente |
| Anker (Index 0–5) | violet, magenta, pale, lilac, green, pink | orange, yellow, pink, turquoise, red, violet |
| Rolle von Grün/Türkis | Grün sparsam (Index 4, erst ab 5 Gruppen) | Türkis bewusst früh (Index 3) als kalter Gegenpol, damit die Ansicht nicht „einfarbig warm“ wirkt |
| Glow (`--glow-strength`, Original) | 1,0 | 0,85 (warme Farben blühen stärker; sonst überstrahlt der Kern) |
| Bloom-Schwelle (→ 09) | 0,62 | 0,70 |
| Gedimmte Punkte (`--data-dim`) | `rgba(255,255,255,.22)` | `rgba(255,236,214,.20)` (warm-grau, damit gedimmte Bereiche nicht kalt herausfallen) |
| Krone der Anatomy (→ 09) | Index 0 + 1 dominant | Index 0 + 1 dominant (Orange-Gelb), Ränder Index 2 + 4 |
| Lesson-Unterscheidung | Puls + Kreuz-Sprite | Puls + Kreuz-Sprite + 1-px-weisser Ring (wegen Rot/Pink in der Palette) |
| Watermark-Tönung | neutral weiss 6 % | neutral weiss 6 % (nie getönt) |
| Ink (Paper) | siehe oben | siehe oben |

Regel: Bedienelemente bleiben in beiden Paletten unverändert weiss/grau. Die Suchlinie (§3.8) bleibt weiss → grün → violett, auch in Lava, weil sie ein Produktzeichen ist und keine Daten trägt.

### 2.4 Schrift

| Familie | Verwendung | Schnitte | Lizenz |
|---|---|---|---|
| **Inter** | gesamte UI, Notes, Chat | 400, 500, 600 (kein 700) | SIL Open Font License 1.1, © The Inter Project Authors |
| **JetBrains Mono** | IDs, Hashes, Sequenzen, Statuszeile, Zähler in Tabellen, Ledger, Zeitstempel, Code-Blöcke | 400, 500 | SIL Open Font License 1.1, © The JetBrains Mono Project Authors |

Einbindung: per `@fontsource/inter` und `@fontsource/jetbrains-mono` (lokal gebündelt, **nie** von einem CDN, die App lädt nichts aus dem Netz). Unterteilungen: latin, latin-ext, greek, cyrillic, vietnamese. Lizenz-Texte liegen unverändert in `app/public/licenses/OFL-Inter.txt` und `OFL-JetBrainsMono.txt` und werden unter Settings → About → „Open-source licences“ angezeigt. Die Schriften werden nicht umbenannt oder verändert; Subsetting nur über die von @fontsource gelieferten Dateien.

OpenType-Features:
- Global: `font-feature-settings: "cv11" 1` (einstöckiges a, ruhiger), `"ss01" 0`.
- Zahlen überall: `font-variant-numeric: tabular-nums` (Klasse `.num`); in Fliesstext-Absätzen (Notes, Reader) proportional.
- Inter ≤ 11 px: `letter-spacing: 0.01em`; ≥ 15 px: `--ls-title`; ≥ 28 px: `--ls-display`.
- Versal-Labels: `text-transform: uppercase; letter-spacing: .08em; font-weight: 500`. **Nie** Versalien im Quelltext schreiben, sondern über CSS, damit Screenreader normal lesen und Übersetzungen nicht brechen.

Typo-Skala mit Einsatz:

| Token | px / Zeile | Schnitt | Einsatz |
|---|---|---|---|
| `micro` | 8 / 10 | Mono 400 | Histogramm-Achse, Skalen-Ticks |
| `label` | 9,5 / 12 | Inter 500, VERSAL, .08em | Section-Header, Spaltenköpfe, Statuszeile, Banner-Präfix |
| `mono-s` | 9,5 / 12 | Mono 400 | Zähler, IDs in Tabellen, Statusdetails |
| `mono` | 10 / 14 | Mono 400 | Ledger-Zeilen, Hashes, Fingerprints |
| `ctl` | 10 / 20 | Inter 500, .02em | Segment-Buttons, Dropdowns im lens |
| `ui` | 11 / 16 | Inter 400 | Navigation, Listen, Buttons, Tooltips |
| `ui-l` | 12 / 18 | Inter 400 | Chat, Detail-Body, Lessons-Regeln |
| `body` | 13 / 20 | Inter 400 | Reader, Journal, Modal-Texte |
| `edit` | 14 / 24 | Inter 400 | Write-Editor |
| `title-s` | 15 / 20 | Inter 600 | Listentitel, Modal-Titel |
| `title` | 18 / 24 | Inter 600 | Detail-Titel, Seitentitel |
| `display` | 28 / 32 | Inter 500 | Kennzahlen (Today), Proof-Zertifikat-Kopf |
| `quote` | 44 / 52 | Inter 400 | Grosses KI-Zitat (skaliert 32–56 mit `clamp(32px, 3.4vw, 56px)`) |

Lange Texte: Titel brechen nach 2 Zeilen mit Ellipse ab (`-webkit-line-clamp: 2`), Listen-Zellen nach 1 Zeile; voller Text im Tooltip und im Detail. Nicht trennbare Strings (Hashes, URLs) brechen mit `overflow-wrap: anywhere`. Silbentrennung (`hyphens: auto`) nur im Reader und im Write-Editor, mit `lang` des Inhalts.

### 2.5 Abstände

| Token | Wert | Typische Verwendung |
|---|---|---|
| `--s-1` | 4 | Abstand Icon ↔ Text, Chip-Innenabstand, Zwischenraum Segmentzeilen |
| `--s-2` | 8 | Innenabstand Zeilen, Abstand zwischen Steuerelementen |
| `--s-3` | 12 | Innenabstand lens und Sidebar (links/rechts), Karten-Padding |
| `--s-4` | 16 | Abstand zwischen Sektionen in Sidebar/lens, Sidebar-Rand oben nach Wortmarke |
| `--s-5` | 20 | Modal-Padding |
| `--s-6` | 24 | Seiten-Padding, Abstand Kopf ↔ Inhalt |
| `--s-8` | 32 | Abstand grosser Blöcke auf Seiten |
| `--s-12` | 48 | Seitenkopf-Höhe |

Ausrichtung: Text-Grundlinien in Sidebar und lens liegen auf einem 4-px-Raster; Zahlen rechtsbündig an einer gemeinsamen Kante 12 px vom Panelrand.

### 2.6 Linien und Rahmen

| Element | Linie |
|---|---|
| Zonen-Trenner A│C, C│D, lens-Rahmen | `var(--hairline) solid var(--line)` |
| Rahmen bedienbarer Elemente (Input, Dropdown, Segment-Gruppe, Schalter) | `1px solid var(--line-control)` |
| Hover auf Rahmen-Element | `1px solid var(--line-strong)` → bei Inputs `--text-2` |
| Popover / Menü / Tooltip (UI) | `1px solid var(--line-strong)` |
| Canvas-Tooltip, Boxed Label (Hub) | `1px solid #FFFFFF` (Theme: `--text`) |
| Tabellenzeilen | `var(--hairline) solid var(--line-soft)` |
| Fokus | `outline: 1px solid var(--line-focus); outline-offset: 1px` (High Contrast 2px/2px). Auf weiss gefüllten Elementen: zusätzlich `box-shadow: inset 0 0 0 1px var(--active-fg)` – das ist die **einzige** erlaubte `box-shadow`-Verwendung. |
| Fehler-Linie | dieselbe Linie wie vorher, flackert 2 × (Deckkraft 1 → 0,2 → 1, je 60 ms), danach bleibt sie `--line-strong` |

Linien „zeichnen sich“ beim Erscheinen von Panels (Boot, Drawer): `stroke-dashoffset` bzw. `scaleX` von 0 → 1 in `--t-panel` von der Ursprungsseite aus (→ 09 für die Boot-Choreografie).

### 2.7 Z-Ebenen

Siehe Token-Block. Regeln: Kein Element erfindet eigene `z-index`-Werte. Popover hängen in einem Portal am `body` (`#portal-root`), damit sie nie von `overflow:hidden` abgeschnitten werden. Der Touch-ID-Sperrbildschirm (`--z-lock`) liegt über allem, auch über der Boot-Sequenz.

### 2.8 Bewegung (UI)

| Element | Bewegung | Token |
|---|---|---|
| Hover-Farbe | Farbwechsel | `--t-instant`, `--ease` |
| Segment-Button | weisse Füllung gleitet zum Ziel-Segment, Textfarbe wechselt bei 50 % | `spring.segment` |
| Schalter | Knopf springt mit ca. 6 % Überschwingen | `spring.toggle` |
| Section einklappen | Höhe per Feder, Inhalte blenden gestaffelt (`--stagger`) | `spring.section` |
| Drawer, Detail, Your AI, lens | gleitet von seiner Kante (x ± Breite), Inhalte gestaffelt, Linie zeichnet sich | `spring.panel` |
| Popover / Menü | `opacity 0→1` + `translateY(-4px→0)` | `--t-ui` |
| Banner | `translateY(-8px→0)` + `opacity` | `spring.banner` |
| Toast | `translateY(8px→0)` + `opacity` | `--t-ui` |
| Zähler | Split-Flap-Rollen pro Ziffer (→ 09), Calm: Überblenden | – |
| Seitenwechsel in Zone C | Inhalt alt `opacity→0` 120 ms, neu Zeilen gestaffelt `opacity` + `translateY(4px→0)`; der Canvas dahinter morpht (→ 09) | `--stagger` |

Alles, was sich bewegt, nutzt nur `transform` und `opacity` (keine Layout-Animationen von `width`/`height` ausser Section-Einklappen, dort über Framer-Motion-`layout`).

### 2.9 Icons

Eigenes Set, `app/src/design/icons/*.svg`, als React-Komponenten. Raster 12 × 12, Strich 1 px, `stroke-linecap: square`, `stroke-linejoin: miter`, keine Füllungen ausser beim Siegel, Farbe `currentColor`. Darstellungsgrösse 12 px (Toolbar 12, Navigation 12, Rail 16 mit 1,33-fach skaliertem Strich auf 1 px korrigiert per `vector-effect: non-scaling-stroke`).

Benötigte Icons (Name → Motiv): `activity` (drei vertikale Striche unterschiedlicher Höhe), `settings` (Achteck mit Mittelpunkt, eckiges Zahnrad), `close` (×), `collapse` (Linie mit Pfeilspitze nach links), `expand`, `chevron-down`, `chevron-right`, `search` (Quadrat mit Diagonale), `ask` (vierzackiger Stern ✦ als Linie), `seal` (§3.18), `lock`, `unlock`, `mic`, `record` (gefüllter Kreis, einzige runde Füllung neben Siegel), `pause`, `play`, `undo`, `redo`, `pin`, `forget` (Quadrat mit durchgestrichener Diagonale), `move`, `link`, `external` (Quadrat mit Pfeil oben rechts), `plus`, `more` (drei 1×1-Quadrate), `filter`, `export`, `import`, `eye`, `eye-off`, `table`, `calendar`, `board`, `gallery`, `list`, `canvas`, `brain` (Ellipse über Linie), `ledger` (gestapelte Linien), `lesson` (Blitz-Zickzack), `direction` (Pfeil), `dead-end` (Pfeil gegen Strich), `inbox`, `today` (Quadrat mit Punkt), `timeline`, `recall` (Kreis-Pfeil), `drag` (2×3 Punkte), `warning` (Dreieck aus Linien, nur in Modals), `check` (für Listen-Auswahl, 6 px Haken).

### 2.10 Cursor, Auswahl, Scrollbalken

- Cursor: Standard-Pfeil; `pointer` nur auf Links und Punkten im Canvas; `grab`/`grabbing` beim Drehen (Space gedrückt) und auf Canvas-Karten; `col-resize` auf Spalten- und Zonen-Griffen; `text` in Eingaben.
- Textauswahl: `::selection { background: var(--violet); color: #fff }` (Paper: `#C9B8FF`, Text `#0B0B0C`). UI-Chrome ist `user-select: none`, Inhalte (Notes, Chat, Ledger, Reader) sind auswählbar.
- Scrollbalken: 6 px breit, Daumen `rgba(255,255,255,.16)`, Hover `.28`, keine Spur, eckig; erscheinen nur beim Scrollen und bei Hover über dem Bereich (macOS-Overlay-Verhalten bleibt). In der lens nur 4 px.

---

## 3. Komponenten

Alle Komponenten liegen in `app/src/design/components/`, je Datei eine Komponente mit CSS-Module, Storybook-ähnlicher Testseite `/__gallery` (nur Dev-Build), die jede Komponente in allen Zuständen nebeneinander zeigt. Diese Galerie ist Grundlage der visuellen Regressionstests.

### 3.1 Buttons

| Variante | Masse | default | hover | active | focus | disabled | loading |
|---|---|---|---|---|---|---|---|
| **Primary** (inverted) | H 24 (auf Seiten/Modals 28), Padding 0 10px (28: 0 12px), Text `ui` 500 | Fläche `--active-bg`, Text `--active-fg` | Fläche `rgba(255,255,255,.86)` | Fläche `rgba(255,255,255,.72)` | Ring 1px `--line-focus`, Offset 2px, + inset 1px schwarz | Fläche transparent, Rahmen 1px `--line`, Text `--text-3`, Cursor default | Text „Working…“, darunter 1-px-Lade-Linie über volle Breite (§3.25), nicht klickbar, `aria-busy=true` |
| **Secondary** | wie Primary | Rahmen 1px `--line-control`, Text `--text` | Fläche `--hover-bg`, Rahmen `--line-strong` | Fläche `--press-bg` | Ring 1px, Offset 1px | Rahmen `--line`, Text `--text-3` | wie Primary |
| **Ghost** (Text-Button) | H 20, Padding 0 4px, Text `ui` | Text `--text-2` | Text `--text` | Text `--text`, `translateY(0.5px)` | Ring | Text `--text-3` | – |
| **Danger** | wie Secondary | Rahmen 1px `--danger`, Text `--danger` | Fläche `--danger`, Text `#000` | Fläche `#E0335E` | Ring | wie Secondary disabled | wie Primary |
| **Icon-Button** | Trefferfläche 24 × 24 (Toolbar 20 × 20 mit 4-px-Abstand), Glyph 12 | Glyph `--text-2` | Glyph `--text`, Fläche `--hover-bg` | Fläche `--press-bg` | Ring | Glyph `--text-3` | Glyph ersetzt durch 12-px-Lade-Strich (1 × 12 Linie, rotiert 90° je 180 ms in Schritten, Motion Off: blinkt) |

Regeln: Höchstens **ein** Primary-Button pro Bereich. Button-Texte sind Verben in Satzschreibung („Set Up“, „Bring it in“, „Prove this idea“ sind Eigennamen-artig gross geschrieben, wie in der Grundlage). Shortcut-Hinweis rechts im Button in Mono 9,5 `--text-label` mit 8 px Abstand (z. B. `Undo ⌘Z`). Mindestbreite 56 px. Tastatur: `Enter`/`Space` lösen aus; in Modals ist der Primary-Button Default (`Enter`), Danger-Buttons sind **nie** Default.

### 3.2 Segment-Buttons

Einsatz: FORM, 2D | 3D, Order, Motion, Table-builder-Formen, Collection-Layouts, Filterleisten.

Anatomie: Gruppe mit 1-px-Rahmen `--line-control`; Segmente durch 1-px-Linien `--line` getrennt; eine weisse Füllung (`--active-bg`) als eigenes absolut positioniertes Element, das per `spring.segment` zum aktiven Segment gleitet (Breite und x animiert).

- Höhe 20, Text `ctl` (10/20, 500, `.02em`), Padding 0 6px, Segmente in einer Zeile gleich breit (`flex: 1`), ausser `fit`-Variante (Breite nach Inhalt).
- In der lens (Innenbreite 140 px) brechen Segmentgruppen auf mehrere Zeilen um; jede Zeile ist eine eigene Gruppe mit eigenem Rahmen, 4 px vertikaler Abstand. Die Füllung springt zwischen Zeilen nicht, sondern blendet in der alten Zeile aus (120 ms) und in der neuen ein (gleitet von der nächstgelegenen Kante).
- **default:** Text `--text-2`. **hover:** Text `--text`, Fläche `--hover-bg`. **active (gedrückt):** Fläche `--press-bg`. **selected:** Text `--active-fg` auf weisser Füllung, Schnitt 600. **focus:** Ring um das einzelne Segment, innen bei selected zusätzlich inset 1px schwarz. **disabled (einzelnes Segment):** Text `--text-3`, Tooltip mit Grund (z. B. „Needs 3D. Press ⇧3.“). **loading:** die neue Form ist gewählt, aber der Layout-Worker rechnet noch: Füllung steht bereits am Ziel, darunter läuft für die Dauer eine 1-px-Lade-Linie innerhalb der Gruppe.
- **Doppel-Segment** „Spheres / Shells“: ein Segment mit zwei Wörtern. Erster Klick wählt Spheres (Wort „Spheres“ schwarz 600, „/ Shells“ 50 % schwarz), zweiter Klick auf das aktive Segment schaltet auf Shells (umgekehrt). Taste `5` verhält sich gleich.
- Tastatur: Gruppe ist eine `radiogroup`; `Tab` fokussiert das gewählte Segment; `←`/`→` (und `↑`/`↓` bei Mehrzeiligkeit) bewegen **und wählen** sofort (Ansichtswechsel startet; ein neuer Tastendruck während eines Morphs bricht ihn ab und morpht weiter, → 09). `Home`/`End` erstes/letztes.
- ARIA: `role="radiogroup"` mit `aria-label` (z. B. „Form“), Segmente `role="radio"` mit `aria-checked`.

### 3.3 Eckige Schalter (Toggle)

- Box 20 × 10 px, Rahmen 1px `--line-control`. Knopf 6 × 6 px, 1 px vom Rahmen innen (also 2 px Abstand zum Box-Rand), eckig.
- **off:** Box transparent, Knopf `--text-2` links. **on:** Box gefüllt `--active-bg`, Knopf `--active-fg` rechts. Übergang `spring.toggle` (Knopf x, Füllung opacity 0→1 in 120 ms).
- Zeile: Label links (`ui` 11 px oder in lens `ctl` 10 px, `--text-2`, on: `--text`), Schalter rechtsbündig 12 px vom Rand. Zeilenhöhe 20, Zeilenabstand 4 (Raster 24 → erfüllt WCAG 2.5.8 über Abstand). Die ganze Zeile ist klickbar.
- **hover:** Rahmen `--line-strong`, Label `--text`. **focus:** Ring um die Box (nicht um die Zeile). **disabled:** Rahmen `--line`, Knopf `--text-3`, Label `--text-3`, Tooltip mit Grund. **loading** (Schalten braucht Backend, z. B. Record Live): Knopf steht in der Mitte, blinkt 2 Hz bis zur Bestätigung; bei Fehler springt er zurück und die Box-Linie flackert (§2.6), Grund in der Statuszeile.
- Kompakt-Variante „Inline-Toggles“ für **Counts · Links · Scatter**: drei Schalter nebeneinander, jeder 20 × 10 mit Label *darunter* in `label`-Stil, Spaltenbreite je 44 px.
- Tastatur: `Space` schaltet, `Enter` ebenfalls. ARIA: `role="switch"`, `aria-checked`.

### 3.4 Dropdown (Select)

- Auslöser H 20 (lens, Inspector) bzw. 24 (Seiten), Rahmen 1px `--line-control`, Padding 0 20px 0 6px, Text `ctl` bzw. `ui` `--text`. Chevron 6 × 4 px (1-px-Linie) 6 px vom rechten Rand. Lange Werte: einzeilig mit Ellipse, voller Wert im Tooltip.
- Mit Label (lens, AXES): Label links in `label`-Stil auf derselben Zeile (Breite 56 px), Auslöser füllt den Rest. Bei Innenbreite < 120 px wandert das Label darüber.
- Liste (Popover, Portal): Breite = Auslöser, mindestens 140, höchstens 280; Rahmen `--line-strong`; Fläche `--panel-raised`; Zeilen H 20 (Seiten 24), Padding 0 8px; gewählter Eintrag mit 4 × 4 px weissem Quadrat links (8 px Einzug für alle Zeilen); hover/aktive Tastaturzeile Fläche `--hover-bg`, Text `--text`; Gruppenüberschriften im `label`-Stil H 20; Trenner 1px `--line`, 4 px Abstand. Max. Höhe 280, danach scrollt die Liste; die Liste öffnet unterhalb, bei Platzmangel oberhalb. Öffnen `opacity` + `translateY(-4px→0)` in `--t-ui`.
- **disabled:** Rahmen `--line`, Text `--text-3`, Chevron `--text-3`. **empty** (keine Optionen): Liste zeigt eine Zeile „Nothing to choose yet“ in `--text-label`. **loading:** Zeile „Loading…“ mit Lade-Linie. **error:** Zeile „Could not load options. Retry“ mit Ghost-Button „Retry“.
- Spezial „Swap“ (AXES): kein Dropdown, sondern Ghost-Button „Swap“ mit Icon ⇅ (zwei Linien-Pfeile), tauscht Across und Down; Animation → 09.
- Tastatur: Fokus auf Auslöser; `Space`/`Enter`/`↓`/`↑` öffnet; in der Liste `↑`/`↓`, `Home`/`End`, Tippen springt zum ersten Treffer (Typeahead, 500 ms Puffer), `Enter` wählt und schliesst, `Esc` schliesst ohne Änderung, `Tab` schliesst und wählt den markierten Eintrag **nicht**. ARIA: Button `aria-haspopup="listbox"`, `aria-expanded`; Liste `role="listbox"`, Optionen `role="option"`, `aria-selected`.

### 3.5 Slider

**Allgemeiner schmaler Slider** (Inspector, Drawer, Table-builder-Glättung):
- Spur 1 px `--line-strong`, Trefferhöhe 20. Gefüllter Teil von links bis Daumen 1 px `--text`. Daumen 2 × 10 px weisses Rechteck (eckig), zentriert auf der Spur. Wertanzeige rechts neben der Spur in `mono-s` `--text-2`, feste Breite 32 px, rechtsbündig (z. B. `0.85`, `2,000 t`).
- **hover:** Daumen 2 × 12, Spur `--text-2`. **active (Ziehen):** Daumen 2 × 12, Wert `--text`. **focus:** Ring 1px um den Daumen, Offset 2px. **disabled:** Spur `--line`, Daumen `--text-3`, Wert `--text-3`.
- Tastatur: `←`/`→` (und `↓`/`↑`) um 1 Schritt, `⇧` + Pfeil um 10 Schritte, `PageUp`/`PageDown` um 25 %, `Home`/`End` Min/Max. Doppelklick auf Daumen setzt Standardwert. ARIA: `role="slider"`, `aria-valuemin/max/now`, `aria-valuetext` mit Einheit.

**ARRANGEMENT-Slider** (lens, Signature-Element):
```
ARRANGEMENT
Anatomy ────────────●──────── lens
         ·    ·    ·    ·         ← Ticks 0 / .25 / .5 / .75 / 1 (1×3 px, --text-3)
Order   [ Oldest first | Newest | Size ]
```
- Breite = Innenbreite der lens (140), Endbeschriftungen „Anatomy“ (links) und „lens“ (rechts) in `label`-Stil **über** der Spur an den Enden, 4 px Abstand. Die jeweils nähere Beschriftung ist `--text`, die andere `--text-label`.
- Spur 1 px; der Abschnitt links des Daumens ist weiss, rechts `--line-strong`. Daumen 2 × 14 px weiss. Beim Ziehen erscheint über dem Daumen ein Mini-Boxed-Label mit dem Wert in Prozent Richtung lens (`42%`, `mono-s`), Rahmen 1px weiss.
- Wert 0…1, stufenlos (Schritt 0,01). Das Ziehen steuert den Morph **direkt** (kein Animationsverzug, der Partikelzustand folgt dem Wert mit einer kritisch gedämpften Feder, → 09). Loslassen rastet **nicht** ein. Doppelklick auf eine Endbeschriftung fährt mit `--t-morph` dorthin.
- `aria-label` „Arrangement“, `aria-valuetext` „{percent} percent toward lens“ bzw. „Anatomy“ bei 0 und „lens“ bei 1.
- Darunter **Order**: Segment-Buttons `Oldest first | Newest | Size` (fit-Variante, ggf. 2 Zeilen).

### 3.6 Texteingabe und Textfeld

- Input H 24, Rahmen 1px `--line-control`, Padding 0 8px, Text `ui`. Platzhalter `--text-label`. Mehrzeiliges Textfeld: Padding 6px 8px, `ui-l`, wächst bis 8 Zeilen, dann scrollt es.
- **hover:** Rahmen `--line-strong`. **focus:** Rahmen `--text`, kein zusätzlicher Ring (der Rahmen *ist* der Ring), Cursor `caret-color: var(--text)`. **disabled:** Rahmen `--line`, Text `--text-3`. **error:** Rahmen `--danger` nur bei Feldern mit echtem Validierungsfehler (z. B. ungültiger Budget-Betrag), darunter Fehlertext `ui` `--text-2` mit Präfix „Error · “ in `--danger`; `aria-invalid=true`, `aria-describedby` auf den Text.
- Feldbeschriftung immer darüber im `label`-Stil, 4 px Abstand; Hilfetext darunter `ui` `--text-label`.
- Geheimnis-Felder (API-Keys): Inhalt maskiert `••••••••`, Ghost-Button „Show“ (nur für 10 s, dann wieder maskiert); Wert wird nie in den React-State gespiegelt, sondern direkt an den Rust-Befehl `keychain_set` übergeben (→ 07).

### 3.7 Versal-Section-Header mit Einklappen

```
ANSWERS                         ▾      ← H 24
Forms that answer a question           ← optionaler Untertitel, ui 11/16, --text-label
```
- Label im `label`-Stil `--text-label`, links bündig mit Inhalt; optionaler Zähler direkt nach dem Label in `mono-s` `--text-3` (z. B. `FOLDERS 8`); Chevron 6 × 4 px rechtsbündig (12 px vom Rand), ▾ offen / ▸ zu (gedreht per `transform`, `spring.ui`).
- Ganze Kopfzeile ist ein `button` mit `aria-expanded` und `aria-controls`. **hover:** Label `--text-2`, Chevron `--text`. **focus:** Ring um die ganze Zeile (Offset −1px, innen). **disabled** (Sektion ohne Inhalt für diese Ansicht): Kopf bleibt sichtbar, Label `--text-3`, Hinweis-Tooltip „Not used by this form“.
- Einklappen: Höhe per `spring.section`; Inhalte verschwinden in umgekehrter Reihenfolge mit `--stagger`. Zustand wird pro Sektion in `settings.ui.sections.{id}` gespeichert und beim nächsten Start wiederhergestellt. `⌥`-Klick klappt alle Sektionen derselben Spalte gleich.
- Abstand: 16 px über jeder Section, 8 px zwischen Kopf und Inhalt.

### 3.8 Suchfeld „Ask or search“ mit Verlaufslinie

```
Ask or search                    ⌘K
───────────────────────────────────   ← 1 px, Verlauf weiss → grün → violett
```
- Breite = Sidebar-Innenbreite (176), Höhe 24, **kein Rahmen**; Text `ui` `--text`, Platzhalter „Ask or search“ in `--text-label`. Rechts Shortcut-Hinweis „⌘K“ als Mini-Boxed-Label (Rahmen 1px `--line`, Padding 0 3px, `mono-s` `--text-label`).
- Linie darunter: 1px, `background: var(--search-gradient)`. **idle:** Deckkraft 0,55. **hover:** 0,8. **focus:** 1,0, ⌘K-Hinweis verschwindet, rechts erscheint stattdessen ein Ghost-Icon „close“ sobald Text da ist. **searching** (Anfrage läuft, KI antwortet oder Index-Suche > 80 ms): `background-size: 200% 100%`, die Position läuft 1,2 s linear endlos von 0 % auf 200 % (Motion Off: Deckkraft pulsiert 0,5 ↔ 1 in 1,2 s). **error** (Suche nicht verfügbar): Linie flackert (§2.6), dann `--line-strong` ohne Verlauf; darunter 1 Zeile `ui` `--text-2`: „Search is unavailable. The index is rebuilding.“ **disabled** (Akte gesperrt): Linie `--line`, Platzhalter „Locked“.
- Eingabe: Ab dem 1. Zeichen öffnet sich das Ergebnis-Flyout (= Command Palette, sidebar-verankerte Variante, §3.21). Jeder Tastendruck löst die Such-Welle im Canvas aus (< 16 ms Budget, → 09).
- `/` (ausserhalb von Textfeldern) fokussiert das Feld ohne Palette; `⌘K` fokussiert und öffnet die Palette sofort mit Vorschlägen; `Esc` leert das Feld (1. Druck) bzw. verlässt es (2. Druck).
- ARIA: `role="combobox"`, `aria-expanded`, `aria-controls` auf die Ergebnisliste, `aria-label` „Ask or search“.

### 3.9 Boxed Label (Canvas)

- Kästchen: Rahmen 1px, Padding 2px 4px, Text `ctl` ohne Zeilenhöhe (10/12), 500, `--text`; Fläche `rgba(0,0,0,.55)` (Paper: `rgba(244,242,236,.7)`), damit es über Partikeln lesbar bleibt (Ausnahme von „keine Fläche“, nur hier). Optional Zahl nach 4 px Abstand in `mono-s` `--text-2` (z. B. `Thesis 450`).
- Varianten: **Hub** (Rahmen `--text`), **Cluster** (Rahmen `--line-strong`, Text `--text-2`), **Axis** (ohne Rahmen, `label`-Stil, für Achsen in ANSWERS), **Lesson** (Rahmen `--lesson`, Text `--text`, Präfix-Glyph Blitz 8 px).
- Zustände: **near-cursor** (Cursor < 80 px): Rahmen und Text auf `--text`. **hover:** Fläche `rgba(255,255,255,.08)`, Cursor `pointer`, verbundene Punkte leuchten (→ 09). **selected:** invertiert (`--active-bg`/`--active-fg`). **focus** (Tab-Navigation durch Labels): Ring 1px Offset 2px. **dimmed** (Filter aktiv, Label nicht betroffen): Deckkraft 0,35.
- Leader-Linie: Wenn das Label > 12 px vom Schwerpunkt seiner Gruppe weg platziert wird, verbindet eine 1-px-Linie `--line-strong` die nächstliegende Ecke mit dem Schwerpunkt.
- Dichte: maximale Anzahl Labels nach Zoom: < 0,5 → 8; 0,5–1 → 16; 1–2 → 32; > 2 → 64; Drawer LABELS „Few“ halbiert, „None“ blendet alle aus (ausser Auswahl). Kollisionsfrei mit ≥ 4 px Abstand; Priorität nach Hub-Score; Platzierung und Animation → 09.
- Klick fokussiert die Gruppe (`F`-Verhalten), Doppelklick öffnet die Hub-Note im Inspector (Zone D). `aria-label` „{name}, {count} entries“.

### 3.10 Tooltips

**Canvas-Tooltip mit Hover-Pfad** (Punkte im Canvas):
```
            ┌──────────────────────────────┐
            │ We should price per seat,    │
            │ not per project – it scales… │
            │ 4 Jun 2026 · Inbox     ● ◦   │
            └──────────────────────────────┘
           /
          /   ← 1-px-Linie, Hover-Pfad
       (·)    ← 6-px-Ring um den Punkt
```
- Kasten: max. 240 breit, Padding 6px 8px, Rahmen 1px `--text`, Fläche `--bg`. Textauszug `ui` 11/16 `--text`, max. 2 Zeilen mit Ellipse (Wortgrenze). Meta-Zeile `label` ohne Versalien, 9,5/12 `--text-2`: Datum (`D MMM YYYY`) · Space oder Ordner; rechts Authorship-Marke (§3.24) und Siegel-Symbol 8 px (§3.18).
- Pfad: 1-px-Linie `--text` vom Rand eines 6-px-Rings um den Punkt zur nächstgelegenen Kastenecke. Der Kasten weicht an den Rand der Form aus: bevorzugte Lage ist ausserhalb der konvexen Hülle der sichtbaren Punkte in Richtung des nächstgelegenen Bildrands, mindestens 24 px vom Punkt, nie über einem anderen hervorgehobenen Punkt, nie über Zone B. Linie zeichnet sich in 120 ms vom Punkt zum Kasten, Kasten blendet nach 60 ms Verzögerung ein.
- Verzögerung `--t-tooltip-cv` (60 ms), Ausblenden 80 ms nach Verlassen; Wechsel zwischen Punkten ohne Verzögerung (Kasten gleitet, `spring.ui`).
- Inhalt bei Notes: Titel (`ui` 500) + 1 Zeile Zusammenfassung; bei Clustern: Name + „{count} entries · {notes} notes“; bei Lessons: Regel + „corrected {n}×“.
- Tastatur: Fokussierte Punkte (Pfeiltasten-Navigation im Canvas, → 09) zeigen denselben Tooltip; er ist `role="tooltip"` und wird über `aria-describedby` am Canvas-Fokuselement angesagt.

**UI-Tooltip** (Buttons, Icons, abgeschnittene Texte):
- Padding 3px 6px, Rahmen 1px `--line-strong`, Fläche `--bg`, Text `ui` 11/16 `--text`, max. 280 breit; Shortcut rechts in `mono-s` `--text-label`. Verzögerung 500 ms, danach 0 ms für benachbarte Elemente innerhalb 300 ms. Position bevorzugt unter dem Element, 6 px Abstand, flippt am Fensterrand. Erscheint auch bei Tastaturfokus.

### 3.11 Banner mit Undo (KI-Aktionen)

```
┌───────────────────────────────────────────────────────────────────┐
│ YOUR AI   Your AI is showing your thesis, last spring    Undo ⌘Z ✕│
└───────────────────────────────────────────────────────────────────┘
  ▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔ ← 1-px-Restzeit-Linie
```
- Position: Zone C, horizontal zentriert, y = 72 (unter Find-Feld und Canvas-Status, §4.5). Breite nach Inhalt, min. 320, max. `min(640px, Zone C − 48px)`. Höhe 28. Rahmen 1px `--line-strong`, Fläche `--bg`.
- Inhalt: Präfix „YOUR AI“ (`label`-Stil `--text-label`, 12 px Abstand) – bei MCP-Aktionen fremder Agenten stattdessen der Client-Name, z. B. „CLAUDE CODE“; Text `ui` `--text`, eine Zeile, Ellipse; Button „Undo“ (Secondary, H 20, mit `⌘Z`); Schliessen-Icon.
- Restzeit-Linie: 1 px `--text-2` am unteren Rand, läuft in `--t-banner-life` (12 s) von voll auf 0; Hover pausiert. Danach gleitet das Banner aus; die Aktion bleibt über `⌘Z` und das Aktionsprotokoll (Your AI, §5.9) rückgängig machbar.
- Mehrere Aktionen: Nur das neueste Banner ist sichtbar; links vor dem Präfix ein Zähler `+2` (Mono), Klick klappt die letzten 3 Banner untereinander auf (4 px Abstand).
- Zustände: **undoing:** Text wird „Undoing…“, Undo-Button disabled, die Animation läuft sichtbar rückwärts (→ 09); danach Text „Undone.“ für 2 s. **undo failed:** Text „Could not undo. {reason}“, Linie flackert, Banner bleibt bis zum Schliessen. **lesson-banner** (neue Lesson): Präfix „NEW LESSON“ in `--lesson`, Text = Regel, Aktionen „Open“ und „Undo“.
- ARIA: `role="status"`, `aria-live="polite"`; Undo per `⌘Z` funktioniert global, solange kein Textfeld fokussiert ist.

### 3.12 Tabellen

**SPACES-Tabelle** (fest unten in der lens):
```
SPACES                NOTES · RECORD
● Business              6111 · 23076
● Writing               1840 ·  9120
● Building               912 ·  5540
NOT IN A SPACE             – ·  3211
2 more
```
- Kopf: Label „SPACES“ links, rechts Spaltenkopf „NOTES · RECORD“ im `label`-Stil `--text-3`. Zeilen H 18, Punkt 6 × 6 (rund, Space-Farbe), 6 px Abstand, Name `ctl` 10/18 `--text` (Ellipse), Zahlen `mono-s` `--text-2` rechtsbündig, Trenner „ · “ in `--text-3`, Zahlen ohne Tausender-Trennung, Ziffern rechts ausgerichtet.
- Sortierung nach `spaces.sort`; die Tabelle zeigt maximal 7 Spaces, der Rest steht in „{n} more“ (Ghost, klappt auf). „NOT IN A SPACE“ immer als letzte Zeile, Punkt `--unsorted` hohl.
- **hover:** Fläche `--hover-bg`, die Punkte dieses Spaces werden im Canvas hervorgehoben, Rest dimmt auf 25 % (→ 09). **click:** filtert alle Ansichten auf diesen Space (Zeile bekommt links einen 2 × 18 px weissen Balken, Name 500); erneuter Klick hebt auf. `⌘`-Klick: Mehrfachauswahl. `⌥`-Klick: alle *ausser* diesem. **focus:** Ring innen. **empty:** „No spaces yet. Spaces appear as your record grows.“ (`ui` `--text-label`). **loading:** Zahlen zeigen `–` und rollen hoch, sobald da (Split-Flap, → 09).

**Daten-Tabelle** (Seiten: Lessons-Tabellenmodus, Ledger, Recall Log, Spaces, Collections, Tasks, Inbox):
- Kopfzeile H 24, sticky, `label`-Stil `--text-label`, unten 1px `--line`. Sortierbare Köpfe: Hover `--text-2`; aktive Sortierung `--text` mit 6-px-Pfeil (▲/▼ aus Linien). Spaltenbreiten per Griff (unsichtbare 6-px-Trefferzone, Hover zeigt 1px `--line-strong`), min. 48 px, Doppelklick = passend.
- Zeilen H 28 (Dichte „Comfortable“) oder 22 („Compact“, Einstellung pro Tabelle in der Toolbar), Zell-Padding 0 8px, Zeilenlinie `--line-soft`. Erste Spalte `ui-l` `--text`, weitere `ui` `--text-2`, Zahlen/IDs Mono rechtsbündig.
- **hover:** Fläche `--hover-bg`. **selected:** Fläche `--selected-bg` + 2-px-weisser Balken links. **focus (Zelle):** Ring 1px innen. **disabled/archived:** Text `--text-3`, kursiv nicht erlaubt (nur Farbe + Badge „ARCHIVED“).
- Mehrfachauswahl: `⌘`-Klick, `⇧`-Klick, `⌘A`; über der Tabelle erscheint dann eine Aktionsleiste (H 32): „{n} selected“ + Aktionen + „Clear“.
- Grosse Datenmengen: virtualisiert ab 200 Zeilen (Fenster ± 20 Zeilen), Scrollen 60 fps bei 1 Mio. Ledger-Zeilen; Zeilenzahl unten rechts in `mono-s` („48,211 rows“). Endloses Nachladen mit Lade-Linie unter der letzten Zeile.
- **empty:** zentrierter Satz + eine Aktion (§3.25). **loading:** Kopf sichtbar, darunter Lade-Linie, Zeilen erscheinen gestaffelt. **error:** Kopf sichtbar, eine Zeile „Could not load. {reason}“ + „Retry“.
- Tastatur: `role="grid"`; Pfeiltasten bewegen Zellfokus, `Enter` öffnet die Zeile im Inspector, `Space` wählt aus, `⌘C` kopiert die markierten Zeilen als TSV, `Esc` hebt Auswahl auf.

### 3.13 Zähler

- Navigations-Zähler: `mono-s` `--text-3`, rechtsbündig 12 px vom Rand; ändert sich der Wert, rollt er per Split-Flap (→ 09), Ziffern als feste Zellen (Monospace), Calm: Überblenden.
- Formatierung: in Tabellen und Nav-Zählern ohne Tausender-Trennung bis 99999; ab 100000 gekürzt `104.2k`, ab 1 Mio. `1.04M` (Tooltip zeigt exakten Wert mit Locale-Trennung). In Sätzen, Statuszeile und Klartext-Antworten immer mit Locale-Trennung (`en`: `47,834`).
- Null: `0` in `--text-3`; unbekannt/noch nicht berechnet: `–`.
- Neue/ungelesene Elemente (Inbox, Lessons): Zahl `--text` statt `--text-3`, davor ein 4 × 4 weisses Quadrat. Kein farbiger Badge.

### 3.14 Statuszeilen

**Sidebar-Status (Zone A, ganz unten, H 40 bei zwei Zeilen / 24 bei einer):**
- Ruhe: `NO AI RUNNING NOW` (`label`-Stil in Mono-Familie, also `mono-s` VERSAL `.06em`, `--text-3`).
- Läuft: Zeile 1 `RUNNING NOW` in `--text`; Zeile 2 `mono-s` `--text-2`: Job-Beschreibung, z. B. `embedding 1,204 / 9,880 · ChatGPT export`; bei mehreren Jobs Zusatz ` · +2 more`. Darunter 1-px-Fortschrittslinie (`--text`, Breite = Fortschritt; unbestimmt: Lade-Linie).
- Weitere Zustände (Zeile 1 / Zeile 2):
  - `PAUSED` / `budget reached · resumes 1 Dec 00:00`
  - `PAUSED` / `paused by you · Resume`
  - `OFFLINE` / `stamps wait until you are online`
  - `WAITING FOR YES` / `estimate ready · 1,240 entries · ~$0.84`
  - `LOCAL AI ONLY` / `Ollama · qwen2.5:14b`
  - `ERROR` / `extraction failed 3× · open Activity` (Zeile 1 flackert einmal)
- Record-Live-Hinweis: Ist Record Live an, steht über der Statuszeile ein 4 × 4 weisses Quadrat + `RECORDING LIVE` (`mono-s` `--text-label`); bei Pause `RECORD LIVE PAUSED` mit hohlem Quadrat.
- Klick auf die Statuszeile öffnet **Activity** (Job-Monitor, §5.37). `aria-live="polite"`, Änderungen höchstens alle 2 s angesagt.

**Canvas-Status (Zone C, oben zentriert):** Text `ui` `--text-2` (z. B. „Living files are loading.“, „Anatomy · 47,834 entries“, „Clock · last 12 months“), darunter 1-px-Linie 120 px breit `--line-strong`, die während Ladevorgängen zur Lade-Linie wird. Bei aktiver KI-Lesung: „reading 214 entries“ in `mono-s` zählt mit (→ 09).

### 3.15 Chat-Nachrichten (Your AI, Ask, Research)

```
YOU · 19:02
Show me everything about my thesis from last spring

YOUR AI · claude-sonnet · 19:02
Your thesis ran from March to June 2026. The turning
point was the switch to panel data [1] [2], after the
first survey failed [3].
Opened: Anatomy · 1 Mar – 31 May 2026 · 214 entries   Undo
```
- Abstand zwischen Nachrichten 16 px; Spaltenpadding 12 px.
- Kopf je Nachricht: `label`-Stil `--text-label`: „YOU“ bzw. „YOUR AI“, dann ` · ` Modellname in `mono-s` (nur KI) ` · ` Uhrzeit `HH:mm`.
- **Mensch:** Text `ui-l` `--text`, 1-px-Linie `--line-strong` links, 8 px Einzug. **KI:** Text `ui-l` `--text`, kein Einzug; Markdown: Absätze 8 px Abstand, Listen mit `–` und 12 px Einzug, Code-Inline Mono 11 px mit Rahmen 1px `--line`, Code-Block Mono 11/16 mit Rahmen `--line`, Padding 8, horizontal scrollbar, Kopieren-Icon oben rechts.
- **Streaming:** Text erscheint fortlaufend; Cursor 6 × 12 px weisses Rechteck am Ende, blinkt 1 s (`steps(2)`), Motion Off: steht still. Quellen-Chips blitzen beim Erscheinen 1× auf (Rahmen 1 → weiss → normal, 240 ms) und ziehen eine Linie zum Punkt im Gehirn (→ 09).
- **Aktionszeile** unter KI-Nachrichten, die das Fenster verändert haben: `ui` `--text-label`: „Opened: {view} · {filter}“ + Ghost-Button „Undo“. Bei mehreren Aktionen je eine Zeile.
- **Fehler:** Nachricht „Your AI could not answer. {reason}“ in `--text-2`, darunter „Try again“ (Ghost). Gründe wörtlich: „No AI is set up. Choose one in Settings → AI providers.“, „The budget for this month is used up.“, „This space is local only. Switch to a local model to ask about it.“, „No entries match. Try a wider time range.“
- **Nur-Gedächtnis-Hinweis:** Wenn „+ world knowledge“ aus ist und die Antwort dünn ist: Fussnote `ui` `--text-label` „Answered only from your record. 3 entries found.“.
- Aktionen pro Nachricht bei Hover (rechts oben, Icon-Buttons 20 × 20): Copy, „Save as note“, „Helpful“/„Not helpful“ (zwei Ghost-Buttons, schreiben `recall_log.helpful`).
- ARIA: Verlauf `role="log"`, `aria-live="polite"` (Streaming wird erst bei Satzende angesagt).

### 3.16 Quellen-Chips

- Inline, H 14, Padding 0 4px, Rahmen 1px `--line-control`, Text `mono-s` 9,5/12 `--text-2`, Inhalt laufende Nummer `1`, `2` … (in Detail-Fussnoten `¹` Stil wird ebenfalls als Chip dargestellt). Vor der Zahl ein 4 × 4 Punkt in der Space-Farbe des Belegs.
- **Web-Quelle** (Research): Rahmen gestrichelt (`1px dashed`), Präfix `↗` statt Punkt, Nummern mit `W` (`W1`). So sind eigene Einträge und Webseiten immer getrennt erkennbar.
- **hover:** Rahmen `--text`, Text `--text`; Beleg leuchtet im Canvas, und ein Vorschau-Tooltip (Canvas-Tooltip-Stil ohne Pfad) zeigt Auszug, Datum, Quelle, Siegel. **active/click:** öffnet den Beleg im Inspector und springt im Canvas hin (Schockwelle → 09). **focus:** Ring. **forgotten** (Beleg wurde vergessen): Text durchgestrichen `--text-3`, Tooltip „This entry was forgotten on {date}.“. **excluded** (Not mine): Tooltip „Marked as not yours.“.
- Unter jeder Antwort mit Belegen eine einklappbare Liste „SOURCES · {n}“: je Zeile Chip, Titel/Auszug (1 Zeile), Datum, Quelle, Siegel.

### 3.17 Authorship-Marken

| Marke | Glyph (6 × 6) | Farbe | Text (Tooltip / VoiceOver) |
|---|---|---|---|
| human | gefülltes Quadrat | `--human` | „Your words“ |
| machine | Quadrat-Umriss | `--machine` | „Machine words · {client}“ |
| quoted | gestrichelter Umriss | `--quoted` | „Quoted · not your words“ |

Reaktions-Badge bei Maschinen-Passagen: `mono-s` VERSAL in Kästchen (H 14, Rahmen `--line`): `KEPT`, `REJECTED`, `REVISED`, `FOLLOWED`. In Notes werden Maschinen-Passagen mit 1-px-Linie `--machine` links markiert, Zitate mit 1-px-gestrichelter Linie `--quoted`.

### 3.18 Siegel-Symbol

Geometrie: Kreis Ø 8 px (Inline), 12 px (Tabellen, Inspector), 24 px (Proof-Dialog), 64 px (Zertifikat). Strich 1 px (bei 64 px: 1,5 px).

| Zustand | Darstellung | Bedeutung | Tooltip (wörtlich) |
|---|---|---|---|
| **voll** | Ring + gefüllte Scheibe `--text` | Eintrag: live erfasst, `claimed_at = sealed_at`. Block: gestempelt | „Verified · sealed {date}, {time}“ bzw. „Stamped · {services}“ |
| **hohl** | nur Ring `--text` | Eintrag: importiert, Datum laut Export nicht verbürgt. Block: nur lokal versiegelt | „Unverified date · claimed {claimed} · sealed {sealed}“ bzw. „Sealed on this Mac · not stamped yet“ |
| **offen** | Ring gepunktet (4 Segmente) `--text-2` | Block von heute, noch nicht versiegelt | „Open · seals at midnight“ |
| **wartend** | Ring + halbe Scheibe (linke Hälfte) | Zeitstempel angefragt, Bestätigung ausstehend (OpenTimestamps pending) | „Stamp pending · usually a few hours“ |
| **rot** | Ring + Scheibe `--danger`, 1-px-Diagonale `--bg` | Kette verletzt | „Chain broken at #{seq} · Verify ledger“ |
| **vergessen** | Ring `--text-3` mit Querstrich | Tombstone | „Forgotten on {date} · hash kept“ |

Zustandswechsel animiert (Split-Flap des Status-Texts, Strahl bei CONFIRMED → 09). Das Symbol ist nie die einzige Information: In Tabellen steht daneben der Status als `mono-s`-Wort (`VERIFIED`, `UNVERIFIED`, `OPEN`, `PENDING`, `BROKEN`, `FORGOTTEN`). VoiceOver liest den Tooltip-Text.

### 3.19 Toasts

- Für System-Rückmeldungen ohne KI-Bezug (Export fertig, Proof gespeichert, Kopiert). KI-Aktionen nutzen das Banner (§3.11).
- Position: Zone C unten zentriert, 16 px über dem unteren Rand (über dem Mini-Histogramm, falls es kollidiert: links davon). Breite nach Inhalt, max. 400. H 32, Padding 0 12px, Rahmen 1px `--line-strong`, Fläche `--bg`, Text `ui` `--text`, optional eine Aktion (Ghost, z. B. „Show in Finder“).
- Lebensdauer `--t-toast` (5 s), Hover pausiert; Fehler-Toasts bleiben bis zum Schliessen und haben Präfix „Error · “ (`--danger`). Höchstens 3 gestapelt (neuester unten, 4 px Abstand); ein vierter ersetzt den ältesten.
- ARIA: `role="status"` (Fehler: `role="alert"`).
- Beispieltexte: „Proof saved · proof-48211.zip“ + „Show in Finder“; „Copied“; „Export finished · 1.2 GB“ + „Show in Finder“; „Ledger verified · 214 days, all green“; „Error · Could not write to the vault folder. Check permissions.“ + „Open Settings“.

### 3.20 Kontextmenüs

- Min. 200, max. 320 breit; Rahmen 1px `--line-strong`; Fläche `--panel-raised`; Padding 4px 0. Zeilen H 22, Padding 0 12px, Text `ui` `--text`, Shortcut rechts `mono-s` `--text-label`, Untermenü-Chevron 6 px rechts. Trenner 1px `--line` mit 4 px Abstand. Gruppenkopf optional im `label`-Stil.
- **hover/Tastatur-aktiv:** Fläche `--hover-bg`. **disabled:** `--text-3`. **destruktiv** („Forget…“): Text `--danger`, immer zuletzt, immer mit Bestätigungsdialog.
- Öffnet am Cursor (Tastatur: `⇧F10` oder Kontextmenü-Taste an der Fokusposition), flippt an Fensterrändern, Untermenüs öffnen nach 150 ms Hover oder `→`, mit „Safe-Triangle“ gegen versehentliches Schliessen.
- Tastatur: `↑`/`↓`, `→`/`←` für Untermenüs, `Enter`, `Esc` (schliesst eine Ebene), Typeahead. ARIA: `role="menu"`, `menuitem`, `menuitemcheckbox`.
- **Canvas-Punkt:** „Open“ (`↩`), „Open in Write“ (`⌘E`), „Show conversation“, „Highlight related“, „Move to space ▸“, „Add to folder ▸“, „Mark as not mine“, „Copy link“ (`⌘⇧C`, `cortex://entry/{id}`), „Prove this…“ (`⌘⇧P`), Trenner, „Forget…“.
- **Hervorgehobene Punkte** (Auswahl/Highlight aktiv, Rechtsklick auf einen davon): „Take away highlight“, „Take away all highlights“ (`⌥`), „Make a folder from these…“, „Make a table from these“, „Ask about these“ (`⌘J`).
- **Note in Liste:** „Open“, „Open in Write“, „Pin“/„Unpin“, „Move to space ▸“, „Show in Finder“, „Copy as Markdown“, „Prove this…“, „Forget…“.
- **Ordner (Sidebar):** „Rename…“, „Merge with… ▸“, „Change colour ▸“ (12 Palettenfarben als 8-px-Punkte in einer Zeile), „Hide from Brain“, „Forget folder…“.

### 3.21 Command Palette

Siehe Bildschirm §5.19 für Inhalte; hier die Komponente.
- **Zentrierte Variante:** Breite 560 (max. Fenster − 64), oben 18 % der Fensterhöhe, Rahmen 1px `--line-strong`, Fläche `--bg`, dahinter Scrim `--scrim` über Zone C (Sidebar bleibt sichtbar). **Sidebar-verankerte Variante:** gleiche Breite, linke Kante = Sidebar-Innenkante, oben direkt unter dem Suchfeld, ohne Scrim; wird verwendet, wenn man im Sidebar-Feld tippt.
- Eingabe H 44, Text `title-s` 15 px 400, Padding 0 16px, Platzhalter „Ask, search or run a command“; darunter die Verlaufslinie (§3.8) über volle Breite.
- Ergebnisliste max. 400 hoch, Abschnittsköpfe `label`-Stil H 24 (Padding 0 16px), Zeilen H 28: Icon 12 (16 px Einzug), Titel `ui-l` `--text` mit Treffer-Hervorhebung (Trefferzeichen `--text` 600, Rest `--text-2`), Meta rechts `ui` `--text-label` (z. B. „Note · Writing“), Shortcut `mono-s`. Aktive Zeile Fläche `--hover-bg` + 2-px-weisser Balken links.
- Fusszeile H 24, `mono-s` `--text-label`: „↩ open · ⌘↩ open in inspector · ⌥↩ ask your AI · esc close“.
- Öffnen: Scrim 120 ms, Panel `opacity` + `scale(.98→1)` in `--t-ui`; Zeilen gestaffelt.

### 3.22 Drawer (rechter Einstellungs-Drawer)

- Öffnet über das Zahnrad oben rechts im Canvas, über das Menü View → „Show View Panel“ oder mit `⌥⌘V`. Kopf-Titel „VIEW“ mit ×. Breite 240, volle Höhe von Zone C, Rahmen links 1px `--line`, Fläche `--bg`. Überlagert Zone C (verschiebt nichts), schliesst Zone D/D2 nicht.
- Kopf H 32: Label „VIEW“ + Icon-Button close. Inhalt scrollt, Padding 12.
- Animation: gleitet von rechts (`spring.panel`), Linie zeichnet sich von oben nach unten, Zeilen erscheinen gestaffelt.
- Kein Fokus-Fang (nicht modal); beim Öffnen springt der Fokus auf den ersten Schalter, `Esc` schliesst und gibt den Fokus an das Zahnrad zurück. Klick in den Canvas schliesst **nicht** (man soll Wirkungen live sehen).
- Inhalt siehe §5.16.

### 3.23 Modals (Bestätigungen)

- Nur für irreversible oder nach aussen wirkende Schritte: Forget, Mark as not mine (grosse Mengen), Set Up-Änderungen an Agent-Konfigurationen, Zeitstempel einschalten, KI-Lauf mit Kosten, Sync-Konflikte.
- Breite 440, Padding 20, Rahmen 1px `--line-strong`, Fläche `--bg`, Scrim `--scrim` über das ganze Fenster. Titel `title-s` 15/20 600. Text `body` 13/20 `--text-2`. Betroffene Mengen als Liste in `mono` (z. B. `214 entries · 3 notes · 12 facts · 1 lesson`). Buttons rechts unten, 8 px Abstand: Secondary „Cancel“ links, Primary/Danger rechts.
- Gefährliche Mengen (> 100 Einträge vergessen): Eingabefeld „Type forget to confirm“, Danger-Button erst danach aktiv.
- Fokus-Fang, `Esc` = Cancel, Fokus startet auf dem sichersten Button (Cancel bei Danger). ARIA `role="alertdialog"` bei Danger, sonst `dialog`, `aria-modal=true`.
- Öffnen `opacity` + `scale(.98→1)`, `--t-ui`.

### 3.24 Inspector-Zeilen (Eigenschaftsliste)

Der Inspector ist die Darstellungsform von Zone D (§4, §5.0): grosser Titel, darunter eine **dichte Eigenschaftsliste**, alle Zeilen durch 1-px-Linien getrennt.

```
PROPERTIES                                   ▾
──────────────────────────────────────────────
SPACE          [ Business            ▾ ]
──────────────────────────────────────────────
PINNED                               [■□]
──────────────────────────────────────────────
STRENGTH       ───────●──────  0.72
──────────────────────────────────────────────
SEALED         ● Verified · 15 May 2026
──────────────────────────────────────────────
SOURCES        214 · Claude Code, ChatGPT
```
- Zeile H 28 (mehrzeilige Werte wachsen in 16-px-Schritten), Padding 0 12px, Linie unten 1px `--line-soft`. Label links, feste Spalte 80 px, `label`-Stil `--text-label`; Wert rechts davon, rechtsbündig bei Schaltern/Zahlen, linksbündig bei Text.
- Werttypen: Text (`ui` `--text`, 1 Zeile, Ellipse, Doppelklick = Inline-Edit, nur wenn editierbar), Zahl (`mono-s`), Dropdown (H 20, §3.4), Schalter (§3.3), schmaler Slider (§3.5, Spurbreite = Wertspalte − 40), Chip-Liste (Tags, umbrechend, Chips H 14), Siegel (§3.18 + Text), Link (Ghost, öffnet Ziel).
- Editierbare Werte zeigen bei Hover ein 1-px-Rahmen-Kästchen `--line-control` um den Wert; nicht editierbare nie. Änderungen wirken sofort (kein Speichern-Knopf) und erzeugen einen `amend`-Eintrag, wo die Grundlage das verlangt (→ 06).
- Gruppierung in einklappbare Sektionen (§3.7).
- Tastatur: `Tab` springt von Wert zu Wert; `Enter` startet Inline-Edit, `Esc` bricht ab, `Enter` übernimmt.

### 3.25 Muster für Laden, Leer, Fehler, Offline

- **Lade-Linie:** 1 px hoch, Spur `--line`, darüber ein 30 % breites Segment im Such-Verlauf, das in 1,2 s von links nach rechts läuft (Motion Off: Segment steht, Deckkraft pulsiert). Wird überall verwendet, wo etwas lädt. Text daneben/darüber in `ui` `--text-label`, z. B. „Loading…“, nur wenn das Laden > 400 ms dauert (davor nichts zeigen, damit nichts flackert).
- **Gestaffeltes Einblenden:** Listenzeilen erscheinen mit `--stagger`, max. 20 Zeilen gestaffelt, der Rest sofort.
- **Leer:** Ein Satz in `ui-l` `--text-2`, mittig im Bereich (bei Seiten: 96 px unter dem Kopf, linksbündig mit dem Inhalt), darunter höchstens **eine** Aktion (Secondary-Button). Keine Illustration, kein Icon. Jeder Leer-Satz ist in §5 wörtlich angegeben.
- **Fehler:** Die betroffene Linie flackert (§2.6); ein Satz „{What} failed. {Why}“ in `ui-l` `--text-2`, Aktion „Retry“; technische Details einklappbar unter „Details“ in `mono` (Fehlercode, Zeitpunkt). Nie ein rotes Popup.
- **Offline:** Nur Funktionen, die Netz brauchen (Zeitstempel, Cloud-KI, Research-Web, Request an Export), zeigen „Offline“ als `mono-s`-Badge und einen Satz, was später passiert („Will stamp when you’re back online.“). Alles Lokale funktioniert unverändert.
- **Sehr lange Texte:** Ellipse nach Regeln §2.4, voller Text in Tooltip/Inspector. **Fremde Schriften:** Fallback-Kette §2.1; RTL-Inhalte (Arabisch, Hebräisch) werden mit `dir="auto"` pro Absatz gesetzt, UI-Chrome bleibt LTR. **Emojis im Inhalt:** Apple Color Emoji, Zeilenhöhe bleibt unverändert (`line-height` fix).

### 3.26 Kleine Fortschrittsbalken

Für „Tags 41%“, „Review 0%“ (Sidebar), Import-Fortschritt pro Quelle, Schema-Abdeckung. Zeile H 16: Label `ui` 11 px `--text-label` links (Breite 56), Spur 1px `--line` (Rest der Breite minus 36), gefüllter Anteil 1px `--text`, Wert rechts `mono-s` `--text-2` (Breite 32, rechtsbündig, `41%`). 0 % zeigt nur die Spur; 100 % füllt und der Wert wird `--text`. Klick öffnet das Zugehörige (Tags → Tagging-Schemas in You, Review → Review). ARIA `role="progressbar"` mit `aria-valuenow`.

### 3.27 Farbstreifen (Paletten-Vorschau)

Für die Palettenliste (DATA COLOURS): 12 Segmente nebeneinander, je 6 × 8 px ohne Abstand (Gesamt 72 × 8), Reihenfolge = Vergabe-Reihenfolge, kein Rahmen. Auf Paper werden die Ink-Werte gezeigt. Mono zeigt hohle Segmente ab Index 6 als 1-px-Umriss.

### 3.28 Legende („BY FOLDER“)

```
BY FOLDER                NOTES · RECORD
● Thesis                   3243 · 11447
● Running                   812 ·  5450
● Unifolio                  640 ·  4012
● Home                      221 ·  1980
All 41 areas
```
Unten links in Zone C, 16 px vom linken und unteren Rand (bzw. rechts neben der lens, falls diese bis unten reicht), Breite 220, kein Rahmen, keine Fläche (nur auf Paper `rgba(244,242,236,.7)`). Kopf: `label`-Stil `--text-label` „BY {dimension}“ – `BY FOLDER`, `BY SPACE`, `BY KIND`, `BY SPEAKER`, `BY AGE`, `BY PROJECT` – je nach Colour-Einstellung; rechts Spaltenkopf „NOTES · RECORD“ (`label`, `--text-3`). Zeilen H 18 wie SPACES-Tabelle (§3.12) mit denselben Zuständen (Hover hebt hervor, Klick filtert, `⌘`-Klick mehrfach). Maximal 6 Zeilen, sortiert nach Records absteigend; darunter Ghost-Link „All {n} areas“ (klappt die Legende auf max. 50 % der Canvas-Höhe auf, dann scrollt sie). Bei Colour = None ist die Legende ausgeblendet. Bei Colour = Age: Farbverlauf-Skala 160 × 4 px mit Beschriftung „older“ / „newer“ statt Zeilen.

---

## 4. Fenster, Zonen und Layout

### 4.1 Natives macOS-Fenster

- Ein echtes macOS-Fenster mit **nativer Titelleiste** und Ampel-Knöpfen. Tauri-Konfiguration: `decorations: true`, `titleBarStyle: "Transparent"`, `theme: "Dark"` (bei Paper `"Light"`), `title: "cortex"`, Mindestgrösse `880 × 560`, Startgrösse 1440 × 900 (bzw. 90 % des Bildschirms, das Kleinere). Die Titelleiste ist 28 px hoch, zeigt den Fenstertitel in der Systemschrift zentriert und hat die Fensterfarbe (`--bg`); darunter eine 1-px-Linie `--line` über die volle Fensterbreite. Der Titel lautet „cortex“ und ergänzt die aktuelle Ansicht: „cortex — Brain“, „cortex — Thesis plan“ (Note-Titel, gekürzt auf 60 Zeichen).
- Die Titelleiste ist Ziehfläche; Doppelklick folgt der Systemeinstellung (Zoom/Minimieren).
- **Vollständige Menüleiste** (§6): cortex · File · Edit · View · Window · Help.
- Die App läuft zusätzlich als **Menüleisten-Symbol** (§5.35). Das Schliessen des Fensters (`⌘W`) beendet nur das Fenster; der Hintergrund-Dienst läuft weiter. `⌘Q` beendet die Oberfläche; „Quit cortex and Stop Recording“ (`⌥⌘Q`) beendet auch den Dienst.

### 4.2 Zonen-Raster

```
┌──────────────────────────── native Titelleiste 28 px ────────────────────────────┐
├────────────┬──────────────────────────────────────────────────────┬──────────────┤
│ A Sidebar  │ C Canvas                                             │ D Inspector  │
│ 200 px     │  ┌──────────┐      [ find in view …        ◇ ]  ⫶ ⚙ │ 268 px       │
│            │  │ B lens   │        Anatomy · 47,834 entries      │   oder       │
│            │  │ 164 px   │                                      │ D2 Your AI   │
│            │  │ schwebt  │                                      │ 300 px       │
│            │  │          │                                      │ (⌘J wechselt)│
│            │  │ SPACES   │  BY FOLDER …              ▁▃▅▂▇ hist │              │
│            │  └──────────┘                                      │              │
└────────────┴──────────────────────────────────────────────────────┴──────────────┘
```
- A: feste Breite 200, volle Höhe unter der Titelleiste, rechts 1px `--line`.
- C: füllt den Rest. Der WebGL-Canvas füllt genau Zone C; B schwebt darüber, D/D2 liegen daneben.
- B: schwebt über C, Abstand 12 px von links und oben in C, Breite 164, Höhe bis 12 px vor der Unterkante von C (scrollt innen). Rahmen 1px `--line`, Fläche `--bg`.
- D (Inspector) bzw. D2 (Your AI): rechts, schiebt C zusammen (nicht überlagernd), links 1px `--line`. Öffnen/Schliessen mit `spring.panel`; der Canvas passt seine Projektion in jedem Frame an, ohne die Partikel neu zu layouten (→ 09). D und D2 schliessen sich gegenseitig aus; `⌘J` wechselt zwischen ihnen (aus D2 zurück in D, wenn eine Auswahl besteht, sonst D2 schliessen).
- Zonen-Breiten von D/D2 sind per Griff (unsichtbare 6-px-Zone auf der Linie, Cursor `col-resize`) zwischen 240 und 480 veränderbar, gespeichert pro Zone. A und B sind fest.

### 4.3 Zone A – Sidebar (200 px)

Von oben nach unten (Innenabstand links/rechts 12 px, Innenbreite 176):

```
cortex                                    ← Wortmarke, 16 px unter Titelleiste
Ask or search                        ⌘K
───────────────────────────────────────── ← Verlaufslinie
◦ Brain                                    ← Nav, H 24
◦ Navigator                          8
◦ Numbers
◦ Timeline
◦ You                                3
◦ Lab                               12
◦ Review                             5
◦ Files                            214
◦ Learn
+ Add
FOLDERS 8                                  ← Section, scrollt
● Thesis                           450
● Running                          545
…
2 new, refresh to show
Tags     ─────────────────────     41%
Review   ─                          0%
[ Mini-Gehirn 176 × 120 ]
4 highlighted. Right-click to take them
away, or press ⌥ for all.
▪ RECORDING LIVE
NO AI RUNNING NOW
```

1. **Wortmarke** „cortex“: Inter 13/16, „cor“ 400 + „tex“ 600, `--text`, `letter-spacing: -0.01em`, 16 px unter der Titelleiste. Klick → Brain. Beim Boot per Text-Scramble (→ 09).
2. **Suchfeld** (§3.8), 12 px darunter.
3. **Navigation**, 16 px darunter. Zehn Zeilen à 24 px: Icon 12 (`--text-2`), 8 px Abstand, Label `ui` 11/16, Zähler rechts (§3.13).

| Eintrag | Öffnet | Inhalt (Bildschirme §5) | Zähler | Kürzel |
|---|---|---|---|---|
| **Brain** | Zone C als Partikel-Canvas mit lens | Formen + ANSWERS (§5.1) | – | `⌘1` |
| **Navigator** | Seite | Ordner-/Space-Baum (Files-Ansicht der Grundlage §10.2), Spaces-Verwaltung, Collections, Canvases (§5.3, §5.6, §5.21, §5.20) | Anzahl Ordner | `⌘2` |
| **Numbers** | Canvas + Table-builder-Panel | Table builder und alle ANSWERS (§5.15) | – | `⌘3` |
| **Timeline** | Seite + Canvas-Diagramme | „When you wrote“, Lifelines, Journal (§5.7, §5.27) | – | `⌘4` |
| **You** | Seite | Looking back (Selbsterkenntnis), Lessons, Preferences & Decisions, Memory Inspector, Recall Log (§5.18, §5.4, §5.10, §5.8) | neue Lessons | `⌘5` |
| **Lab** | Seite | Directions & Dead Ends, Research, Studio (§5.11, §5.23, §5.22) | offene Directions | `⌘6` |
| **Review** | Seite | Today/Morning Brief, Inbox, Daily Review, Tasks (§5.2, §5.5, §5.24, §5.26) | offene Inbox-Punkte | `⌘7` |
| **Files** | Seite | Quellen, Dokumente, Reader-Bibliothek, Meetings, Screen Memory, Ledger (§5.39, §5.24, §5.25, §5.28, §5.12) | Quellen | `⌘8` |
| **Learn** | Seite | Tutorial „Talk to it“ 1–6, Lernkarten, Tastenkürzel (§5.17) | fällige Karten | `⌘9` |
| **+ Add** | Menü | §5.13 | – | `⌘N` neue Note, `⌥⌘K` Schnellerfassung |

   Zustände: **default** Label `--text-2`, Icon `--text-3`. **hover** Label `--text`, Fläche `--hover-bg`. **active (gewählt)** Label `--text` 500, Icon `--text`, 2 × 24 px weisser Balken am linken Sidebar-Rand (x = 0, also 12 px links vom Icon). **focus** Ring innen. Die Grundlage-Begriffe Write, Today, Lessons, Directions, Inbox, Ledger, Recall Log und Settings bleiben als Bildschirme erhalten und sind über diese Bereiche, die Command Palette und die Menüleiste erreichbar (Write: jede Note → Edit, `⌘N`, `⌘E`; Settings: `⌘,`).
4. **FOLDERS** (Section-Header mit Gesamtzahl, §3.7), 16 px darunter. Zeilen H 20: Punkt 6 × 6 in Palettenfarbe, 8 px, Name `ui` `--text-2` (Ellipse), Zahl `mono-s` `--text-3` rechtsbündig. Hover: Name `--text`, Ordner leuchtet im Canvas. Klick: filtert/fokussiert im Brain (und öffnet ihn im Navigator, wenn dieser aktiv ist). Drag & Drop von Punkten/Notes auf einen Ordner legt sie ab (Ordner-Zeile: Rahmen 1px `--text` während des Hover mit Last). Dieser Bereich ist der einzige flexible: `flex: 1`, min. 60 px, scrollt.
5. **Neu-Hinweis** „{n} new, refresh to show“ (`ui` `--text-label`, ganze Zeile klickbar, H 20): erscheint, wenn seit dem letzten Layout neue Einträge angekommen sind und die aktive Ansicht nicht automatisch neu layoutet (z. B. während der Mensch eine Auswahl hat). Klick → neue Punkte fliegen ein (→ 09), Zeile verschwindet. `⌘R` hat dieselbe Wirkung.
6. **Fortschrittsbalken** (§3.26): „Tags“ (Abdeckung des aktiven Tagging-Schemas) und „Review“ (Anteil der heutigen Review-Punkte erledigt). Je H 16, 4 px Abstand.
7. **Mini-Gehirn** 176 × 120 (Grundlage: ca. 180 × 120), 8 px darunter: Live-Miniatur der aktuell aktiven Hubs (Punkte + Linien) in der Gehirn-Silhouette, Punkte atmen leicht; eigener kleiner WebGL-Kontext oder 2D-Canvas mit max. 400 Punkten (→ 09). Klick auf einen Punkt springt zum Hub im Brain; Hover zeigt UI-Tooltip mit Hub-Namen. Kein Rahmen. Ohne Daten: Silhouette als 1-px-Kontur `--line` + Text darunter.
8. **Hilfetext** zur aktuellen Auswahl, 4 px darunter: `ui` 11/16 `--text-label`, max. 3 Zeilen (dann Ellipse). Wörtliche Texte nach Kontext:
   - nichts ausgewählt (Brain): „Drag to turn. Scroll to zoom. Click a point to open it.“
   - Highlight aktiv: „{n} highlighted. Right-click to take them away, or press ⌥ for all.“
   - Ordner gefiltert: „Showing {folder}. Click it again to show everything.“
   - Zeitraum gesetzt: „{from} – {to} applies to every view. Press Esc to clear.“
   - Note gewählt: „{title}. Press F to focus, E to edit.“
   - Your AI aktiv: „Your AI can change this window. Every change has Undo.“
   - Leer (noch keine Akte): „Nothing here yet. Add a source to begin.“
9. **Record-Live-Zeile** und **Statuszeile** (§3.14), ganz unten, 12 px unterer Abstand.

Höhenregeln: Fensterhöhe < 760 → Mini-Gehirn ausgeblendet; < 680 → Hilfetext auf 1 Zeile, Fortschrittsbalken ausgeblendet (Werte bleiben im Tooltip der Nav-Einträge You/Review); < 620 → Neu-Hinweis wandert als Zähler-Badge an „Brain“.

### 4.4 Zone B – lens (164 px)

- Kopfzeile H 28: Text „lens“ (`ui` 11 px 500, kleingeschrieben, `--text`), rechts Icon-Buttons „Collapse“ (Linie) und „Close“ (×), je 20 × 20.
- **Eingeklappt:** nur die Kopfzeile bleibt (164 × 28). **Geschlossen:** verschwindet; an der linken Canvas-Kante erscheint ein vertikales Boxed Label „lens“ (um 90° gedreht, 20 × 48), Klick öffnet. `⌥⌘L` schaltet.
- Inhalt scrollt (Scrollbalken 4 px); unten **fest** die SPACES-Tabelle (§3.12) mit 1px `--line` darüber, max. 9 Zeilen hoch, dann „{n} more“.
- Reihenfolge der Sektionen und ihre Bedienelemente: §5.1.
- Die lens existiert nur im Brain und in Numbers. Auf Seiten (§4.6) wird sie ausgeblendet (gleitet nach links, `spring.panel`) und kehrt zurück.

### 4.5 Zone C – Canvas

Feste Overlays (alle in Zone C, Abstand zum Rand 12 px, wenn nicht anders angegeben):

| Element | Position | Masse | Inhalt |
|---|---|---|---|
| **Find in view** | oben zentriert, y = 12 | 280 × 24 | schmales Suchfeld (Rahmen 1px `--line-control`, Platzhalter „Find in view“), rechts darin ein Chat-Symbol (Icon `ask`, 20 × 20) – Klick oder `⌘↩` schickt den Text an Your AI (öffnet D2). Tippen hebt live Treffer im Canvas hervor (Such-Welle → 09). `⌘F` fokussiert. Unterschied zum Sidebar-Feld: wirkt nur auf die aktuelle Ansicht, keine Palette. |
| **Canvas-Status** | darunter, y = 44 | Text + 120-px-Linie | §3.14 |
| **Banner** | y = 72 | §3.11 | KI-Aktionen |
| **Grosses Zitat** | Mitte | §5.1 / → 09 | |
| **Activity / Settings** | oben rechts | je 20 × 20, 4 px Abstand | `activity` öffnet Activity (§5.37), `settings` öffnet den VIEW-Drawer (§5.16) |
| **Legende** | unten links | §3.28 | |
| **Mini-Histogramm** | unten rechts | 240 × 40 | Aktivität über die ganze Zeit, Balken 1 px pro Tag (aggregiert), Brush zum Setzen des Zeitraums, Achse `micro` mit Jahren; Darstellung und Scrubbing → 09. Gesetzter Zeitraum: Brush-Bereich mit 1-px-weissem Rahmen, darüber „{from} – {to}“ in `mono-s` und × zum Löschen. |
| **Wasserzeichen** | hinter Kreis-Ansichten | → 09 | |

Wenn D/D2 schmaler machen: Find-Feld schrumpft bis 200, darunter wird es zum Icon-Button (`search`), der das Feld als Popover öffnet.

### 4.6 Seiten-Modus von Zone C

Alle Bereiche ausser Brain und Numbers sind **Seiten** in Zone C:
- Der Partikel-Canvas bleibt montiert und läuft gedimmt (10 % Deckkraft, 30 fps) weiter, damit beim Wechsel nie ein leerer Frame entsteht; der Wechsel Brain → Seite ist ein Morph-Schnitt (→ 09).
- Seitenkopf H 48 (+ Unterzeile): Breadcrumb im `label`-Stil (`YOU / LESSONS`), darunter Titel `title` 18/24 600; rechts Seiten-Aktionen (max. 1 Primary). Darunter Tab-Leiste H 32 (Segment-Buttons fit-Variante, linksbündig) für die Unterbereiche, dann 1px `--line`, dann Filterleiste H 32 (falls nötig), dann Inhalt mit `--page-pad` 24 und `--page-max` 1040 (linksbündig).
- Die Tabs sind per `⌃Tab`/`⌃⇧Tab` wechselbar; die zuletzt offene Unterseite pro Bereich wird gespeichert.

### 4.7 Zone D – Inspector (268 px) und D2 – Your AI (300 px)

**Inspector** (Detail-Spalte der Grundlage in Inspektor-Form):
- Kopf: Titel gross (`title` 18/24 600, max. 3 Zeilen), darunter Meta-Zeile `ui` `--text-label` (z. B. „✦ cortex's note · 15 May 2026“ oder „Your entry · 4 Jun 2026 · Claude Code“). Rechts oben Icon-Buttons: Pin, More (Kontextmenü), Close.
- Darunter **Eigenschaftsliste** (§3.24) in Sektionen, dann Inhalt (Markdown-Body, Belege, Backlinks …), siehe §5.0.
- Ohne Auswahl (über `⌥⌘I` oder View → „Show Inspector“ geöffnet) zeigt er **„This view“**: Titel = Name der Ansicht (z. B. „Clusters“), Eigenschaften der Ansicht (Form, 2D/3D, Colour, Size, Filter, Zeitraum, Anzahl sichtbarer Punkte, Arrangement-Wert), alle direkt editierbar.
- Leer-Zustand ohne Akte: „Select a point, a note or a row to see it here.“

**Your AI (D2):** §5.9.

### 4.8 Kleine Fenster, Vollbild, mehrere Monitore

| Fensterbreite | Verhalten |
|---|---|
| ≥ 1600 | Alles sichtbar; D/D2 dürfen auf 360 wachsen. |
| 1280–1599 | Standard. |
| 1100–1279 | Öffnet sich D/D2, klappt die lens automatisch ein (nur Kopf); schliesst D/D2, klappt sie wieder auf (wenn sie vorher offen war). |
| 960–1099 | D/D2 **überlagern** Zone C als Panel (`--z-overlay-zone`) statt sie zu verkleinern; Legende auf 3 Zeilen. Mini-Histogramm 160 breit. |
| 880–959 | Sidebar wird zur **Rail** (48 px): nur Icons der Navigation (16 px), Suchfeld wird Icon, Ordner/Mini-Gehirn/Hilfetext ausgeblendet, Status als 4-px-Quadrat (weiss = läuft). Hover über die Rail oder `⌃⌘S` klappt sie als Overlay (200 px) auf. Find-Feld wird Icon. |
| < 880 | nicht möglich (Mindestgrösse). |

- **Vollbild** (`⌃⌘F` oder grüner Ampel-Knopf): macOS blendet die Titelleiste aus; Zonen beginnen bei y = 0; Bewegt man die Maus an den oberen Rand, erscheint die native Titelleiste mit Menüleiste. Zusätzlich **„Canvas only“** (`⇧⌘F`): blendet A, B, D aus, nur Zone C mit ihren Overlays; `Esc` zurück.
- **Mehrere Monitore:** Fensterposition und -grösse werden pro Monitor-Konstellation gespeichert (Schlüssel = sortierte Display-IDs). Fehlt beim Start der gespeicherte Monitor, öffnet das Fenster zentriert auf dem Hauptmonitor mit 90 %. Beim Verschieben auf einen Monitor mit anderem Skalierungsfaktor oder anderer Bildrate (ProMotion 120 Hz ↔ 60 Hz) passt der Canvas `devicePixelRatio` und Frame-Budget an, ohne Zustand zu verlieren (→ 09).
- **Present on Other Display** (`⌥⌘P`): öffnet ein zweites, randloses Vollbild-Fenster nur mit Zone C auf dem anderen Monitor, synchron zur Auswahl und Ansicht des Hauptfensters (für Vorträge und Aufnahmen). Ohne zweiten Monitor ist der Menüpunkt deaktiviert („Connect a second display to present.“).
- **Aufnahme-Modus** (Demo-Film, Grundlage §9.3c): feste Fenstergrössen 1080 × 1920 (9:16, intern skaliert 0,5) und 1920 × 1080, Cursor ausgeblendet; gestartet über `cortex demo record` (→ 07/09), in der UI nur im Dev-Menü.

---

## 5. Bildschirme

Format je Bildschirm: Ort · Wireframe · Elemente und Texte · Zustände · Interaktion. Alle Datumsangaben im UI-Format `D MMM YYYY` (en: „4 Jun 2026“), Zeiten `HH:mm` (24 h, Locale-abhängig §9).

### 5.0 Inspector-Inhalte (Zone D)

**Note** (von cortex verdichtet oder vom Menschen geschrieben):
```
Unifolio planning notes: pricing,          [pin] [⋯] [×]
tax, behavior
✦ cortex's note · 15 May 2026
PROPERTIES                                          ▾
SPACE       [ Business           ▾ ]
FOLDER      [ Unifolio           ▾ ]
PINNED                                 [□■]
STRENGTH    ─────────●────   0.72
SEALED      ○ Unverified · claimed 3 Mar 2024
SOURCES     214 · Claude Code, ChatGPT
WRITTEN BY  cortex · claude-sonnet · run 41
─────────────────────────────────────────────
Body (Markdown, ui-l 12/18) mit Fussnoten-Chips [1]
EVIDENCE · 14  ▾   BACKLINKS · 6  ▾   RELATED · 5 ▾
LESSONS THAT APPLY · 2  ▾   HISTORY · 4 layers  ▾
[ Edit ] [ Pin ] [ Move to space ] [ Forget… ]
```
- Meta-Zeile: „✦ cortex's note · {date}“ für Agent-Notes, „Your note · {date}“ für eigene. Bei vorhandenem Obsidian-Pfad zusätzlich Ghost „Show in Finder“.
- Body: Überschriften H1 15/20 600, H2 12/18 600 VERSAL-frei, Absätze 8 px Abstand, `[[Links]]` als unterstrichener Text (1px `--line-strong`, Hover `--text`), Fussnoten als Quellen-Chips (§3.16); Klick springt zum Record im Canvas und lässt ihn aufleuchten (→ 09).
- HISTORY: datierte Schichten, je Zeile Siegel 12, Datum, Autor, „+12 −3“ (Mono); Klick zeigt Diff inline (entfernt: durchgestrichen `--text-3`, neu: `--text` mit 1-px-Unterstrich).
- Buttons am Ende (Grundlage): „Edit“ (Primary, `E`), „Pin“, „Move to space“, „Forget…“ (Danger, öffnet Modal mit Mengen).

**Hub-Note** (Bereichs-Hub einer Agent-Verdichtung):
```
Thesis
Area hub · active · 3 Mar 2025 to 28 Jun 2026
A model's hub, not your words. Each statement shows
the passages of your record it rests on.
Show what this came from
WHAT IT IS
– A master's thesis on household saving under inflation.
    You: "I'll do it on saving, not on housing" · 3 Mar 2025
    Assistant: "Panel data would let you…" · 4 Mar 2025
WHERE IT STANDS
– Chapter 3 is drafted; the survey was dropped.
    You: "forget the survey, it won't get enough answers" · 9 May 2026
```
- Zeile 2 in `ui` `--text-label`: „Area hub · {active|quiet|closed} · {first} to {last}“.
- Hinweis in `ui` `--text-2`, 8 px darunter, wörtlich: „A model's hub, not your words. Each statement shows the passages of your record it rests on.“
- Ghost-Link „Show what this came from“ → hebt alle Belege im Canvas hervor und setzt den Hilfetext.
- Abschnitte im `label`-Stil: „WHAT IT IS“, „WHERE IT STANDS“ (weitere, wenn vorhanden: „DECISIONS“, „OPEN“, „LESSONS“). Aussagen als Liste `ui-l` `--text` mit „–“. Unter jeder Aussage die Belege, 12 px eingerückt, **kursiv**, `ui` `--text-2`: „You: "{quote}" · {date}“ bzw. „Assistant: "{quote}" · {date}“ (bei Zitaten Dritter „Quoted: …“). Max. 2 Belege sichtbar, dann „+{n} more“. Klick auf einen Beleg → Record im Canvas.

**Einzelner Eintrag (Record):** Kopf = erste Zeile des Texts (max. 3 Zeilen); Meta „{Your words|Machine words · client|Quoted} · {date} · {source}“. Eigenschaften: KIND, SPACE, PROJECT, SPEAKER (Authorship-Marke), REACTION (bei Maschine), CLAIMED, SEALED (Siegel), SEQ (`#48211`, Mono), CONVERSATION (Link). Dann Volltext (`ui-l`, auswählbar, `‹secret:api_key›`-Platzhalter als Mono-Kästchen mit Tooltip „Hidden secret. Manage in Inbox.“), dann Aktionen „Show conversation“, „Amend…“, „Prove this…“, „Mark as not mine“, „Forget…“.

**Lesson:** Kopf = Regel; Meta „Lesson · {severity} · corrected {n}×“. Eigenschaften: SEVERITY (Dropdown Low/Med/High/Critical), STATUS (Active/Archived), TRIGGERED (`41×`), VIOLATED (`2×`), LAST USED. Felder (editierbar, Inline): MISTAKE, CORRECTION, RULE, APPLIES WHEN, NEVER WHEN, EXAMPLES. Belege mit Zitaten wie bei Hubs.

Zustände: **loading** (Daten > 400 ms): Titel steht sofort (aus Canvas-Cache), Eigenschaften mit Lade-Linie. **error:** „Could not open this. It may have been forgotten.“ + „Close“. **forgotten:** Kopf „Forgotten entry“, Meta „Forgotten on {date} · hash kept in the ledger“, keine Inhalte.

### 5.1 Brain (Canvas + lens)

```
┌ lens ───────────[–][×]┐        [ Find in view           ◇ ]        ⫶ ⚙
│ ARRANGEMENT           │           Calendar · 1,320 days
│ Anatomy ─────●── lens │
│ Order [Oldest|New|Siz]│
│ FORM                  │
│ [Anatomy|Grid|Ribbon] │                    (Partikel → 09)
│ [Wheel|Spheres/Shells]│
│ [Clusters | Folders ] │
│ [   2D   |   3D     ] │
│ Which days did I think?│
│ Written on 1,320 days,│
│ the longest run 78    │
│ days in a row, to     │
│ 28 June 2026.         │
│ Counts Links Scatter  │
│ ANSWERS            ▾  │
│ AXES               ▾  │
│ WHAT SHOWS         ▾  │
│ MERGE AND FOLD     ▾  │
│ SAVED TABLES       ▾  │
│ Export counts         │
│ Export picture        │
│ SPACES  NOTES · RECORD│
└───────────────────────┘ BY FOLDER …                     ▁▂▅▃▇▂ histogram
```

lens-Sektionen (Reihenfolge fix):
1. **ARRANGEMENT** – Slider Anatomy ↔ lens (§3.5), darunter Order `Oldest first | Newest | Size`.
2. **FORM** – Segment-Gruppen in drei Zeilen: `Anatomy · Grid · Ribbon`, `Wheel · Spheres / Shells`, `Clusters · Folders`; darunter `2D | 3D`. Tasten `1`–`7` in dieser Reihenfolge, `⇧2`/`⇧3` für 2D/3D (über `event.code`, also auch auf Tastaturen, auf denen `⇧2` ein anderes Zeichen erzeugt). Ist eine ANSWER aktiv, ist keine FORM gewählt (alle Segmente default).
3. **Frage + Antwort** in Klartext (ohne Kopf): Frage `ui` `--text-label`, Antwort `ui-l` `--text`, 4 px Abstand; Zahlen in der Antwort `tabular-nums`. Die Antwort wird live aus den Daten berechnet (→ 05/09); beim Wechsel decodiert sie per Text-Scramble (Calm/Off: Überblenden). Beispiele (wörtlich):
   - Calendar → „Which days did I think?“ → „Written on 1,320 days, the longest run 78 days in a row, to 28 June 2026.“
   - Clock → „What is my rhythm by hour, weekday and season?“ → „Busiest at 19:00, most of all Business at 20:00.“
   - Chord → „Which areas are connected, and by what?“ → „The strongest bridge is between user and assistant, 18,932 entries.“
   - Columns → „How much did I write over time, and of what?“ → „47,834 in all over 9 months, the most in one: 18,816.“
   - Anatomy → „What does my record look like?“ → „47,834 entries in 41 areas. Thesis is the largest, with 11,447.“
   - Laden: Antwort „Counting…“ mit Lade-Linie; zu wenig Daten: „Not enough entries to answer yet.“
4. **Counts · Links · Scatter** – Inline-Toggles (§3.3).
5. **ANSWERS** (Untertitel „Forms that answer a question“) – Segment-Gruppen à 3: `Stream · Flow · Chord`, `Clock · Calendar · Returns`, `Lifelines · Balance · Waves`, `Columns · Bars · Ranks`, `Quiet · Strata · Seals`, `Origins · Directions`. Tooltip je Button = Frage der Answer.
6. **AXES** – Dropdowns je nach Ansicht (nur relevante sichtbar, sonst Section disabled): *Around* (Hour of the day, Weekday, Month), *Rings* (Space, Project, Speaker), *Clusters by* (Speaker, Layer, Kind, Project, Space), *Then by* (Hub, None), *Across* (Month, Week), *Down*, *Stacked* (What it is), *Order* (Name, Count, Date), Ghost „Swap“.
7. **WHAT SHOWS** – *Colour* (None, Space, Folder, Kind, Speaker, Age), *Size* (Entries, Links, Hub score), *Filter* (Dropdown mit Suche), *Split* (None, Space, Speaker, Year), Schalter *Hide unsorted*.
8. **MERGE AND FOLD** – Liste der Werte der aktuellen Achse (bei Calendar: Tage, bei Columns: Monate, bei Bars: Gruppen) als Checkbox-Zeilen H 18: Checkbox (§3.29) · Wert (`ctl`) · Anzahl (`mono-s` rechts). Max. 12 sichtbar, dann scrollt die Liste (max. 216 hoch). Darunter Hinweis `ui` `--text-label`: „Choose two or more of the days above to merge them into one.“ (Wort „days“ wechselt mit der Achse: „months“, „groups“). Sind ≥ 2 gewählt: Secondary-Button „Merge {n}“. Darunter Dropdown „Largest:“ mit `all`, `5`, `10`, `20`, `50` (zeigt nur die grössten n, Rest als „Other“).
9. **SAVED TABLES** – leer: „None saved yet · export“ (`ui` `--text-label`, „export“ als Ghost-Link → Export-Menü). Eingabe „Name this table“ (H 20) + Secondary-Button „Save“ (disabled bis Text da). Gespeicherte Ansichten als Zeilen (Name, Datum, ⋯-Menü: Open, Rename, Duplicate, Delete).
10. **Export** – zwei Ghost-Buttons untereinander: „Export counts“ (CSV der aktuell gezeigten Zahlen) und „Export picture“ (Menü: PNG 2×, SVG, Transparent PNG). Erfolg → Toast „Saved {file}“ + „Show in Finder“.
11. **SPACES** (fest unten, §3.12).

**Grosses Zitat** (KI liest gerade, Grundlage §9.4): mittig über Zone C, `quote`-Stil, Weiss, in typografischen Anführungszeichen „“ (en: “ ”), max. 70 % der Canvas-Breite, max. 2 Zeilen (sonst gekürzt mit …), darunter 12 px `label`-Stil `--text-label`: „{CLIENT} · reading {n} entries“. Ein-/Ausblendung und Dauer (2 s) → 09. Das Zitat fängt keine Mausereignisse ab. VoiceOver kündigt es einmal an („Claude Code is reading your record: {request}“).

Zustände:
- **Erster Import / Laden:** Canvas-Status „Living files are loading.“, Punkte fliegen einzeln ein (→ 09); lens zeigt echte Zahlen, die hochrollen.
- **Leer (keine Akte):** In der Mitte ein einzelner pulsierender Punkt (→ 09), darunter `ui-l` `--text-2` „Your brain is empty. Bring in a source to watch it grow.“ und Primary „Bring in…“ sowie Ghost „Explore the demo corpus“.
- **Demo-Akte aktiv:** Boxed Label oben links neben der lens-Kante „DEMO CORPUS“ + Ghost „Remove“.
- **Filter ergibt nichts:** Canvas-Status „No entries match. {filter} · Clear“.
- **Sehr viele Daten:** Canvas-Status „Showing 100,000 of 312,480 entries · small groups merged“ (LOD → 09).
- **Fehler (WebGL2 fehlt / GPU-Verlust):** Statt Partikeln Text „This Mac can’t draw the brain right now. {reason}“ + „Try again“ + Ghost „Open Navigator instead“; lens bleibt bedienbar (Antworten in Klartext funktionieren weiter).

Interaktion: Ziehen = drehen (3D) bzw. verschieben (2D), Scrollen/Pinch = zoomen, `Space` halten = drehen mit Maus, Klick auf Punkt = Auswahl → Inspector, Doppelklick = Fokus (`F`), Rechtsklick = Kontextmenü (§3.20), `L` = Lessons-Overlay, `Esc` = Auswahl/Zeitraum/Filter schrittweise lösen. Pfeiltasten bei fokussiertem Canvas bewegen den Fokus zum nächstgelegenen Punkt in der Richtung (→ 09), `Enter` öffnet ihn.

### 5.2 Today / Morning Brief (Review → Today)

```
REVIEW / TODAY
Tuesday, 2 December 2026                       [ Mark all seen ]
 41×                 87%                3              2
 read by your AIs    mistakes avoided   new lessons    to decide
──────────────────────────────────────────────────────────────────
NEW LESSONS · 3
  ⚡ Before long renders, ask first.   critical · corrected 3× · Claude Code
CONTRADICTIONS TO DECIDE · 2                         Open Inbox
UNCONNECTED THOUGHTS · 1
  "panel data for the thesis"  ↔  "per-seat pricing at Unifolio"
  Writing · 4 Mar 2025              Business · 12 Oct 2026     [Look]
A YEAR AGO TODAY
FORGOTTEN IDEAS · 4
NEW SINCE YESTERDAY · 1,204 entries · 3 sources
SEALED · Yesterday's block  ● STAMPED · fingerprint 9f3a…c21e
```
- Kennzahlen-Reihe: vier Spalten, Zahl `display` 28/32 500, Beschriftung `ui` `--text-label`; Zahlen rollen beim Öffnen hoch (Split-Flap → 09). Texte: „read by your AIs“, „mistakes avoided“ (aus Lesson-Replay-Benchmark, → 05; ohne Messung „–“ und Tooltip „Run the replay benchmark in Settings → Memory to measure this.“), „new lessons“, „to decide“.
- Sektionen mit `label`-Kopf und Zähler; je max. 5 Zeilen, dann „Show all“. Zeilen H 28 mit Quelle und Datum; Klick öffnet im Inspector, „Look“ zeigt beide Einträge im Brain (Suchlicht → 09).
- „A YEAR AGO TODAY“: ein Zitat `body` kursiv mit „You · {date}“; „FORGOTTEN IDEAS“: Directions ohne Aktivität > 90 Tage; „SEALED“: Status des gestrigen Blocks mit Siegel und Fingerprint (Mono, gekürzt `9f3a…c21e`, Klick kopiert ganz).
- **Leer:** „Nothing new since yesterday. Your record is quiet.“ **Loading (Brief wird geschrieben):** „Writing your morning brief…“ + Lade-Linie; Zeilen erscheinen, sobald fertig. **Kein KI-Modus (No AI):** Brief ohne Verdichtung; Sektionen NEW LESSONS/UNCONNECTED THOUGHTS zeigen „Needs an AI. Choose one in Settings → AI providers.“ **Fehler:** „The brief could not be written. {reason}“ + „Retry“.

### 5.3 Navigator (Ordner-Baum, „Files“ der Grundlage §10.2)

Tabs: `Folders · Spaces · Collections · Canvases`. Tab **Folders**:
```
NAVIGATOR / FOLDERS                       [ Make my folders ] [⋯]
[ Search folders ]   Sort [ Last active ▾ ]   [ Compact | Comfortable ]
NAME                              ENTRIES  NOTES  ACTIVE        SEAL
▾ ● Business                        23076   6111  today          ●
   ▾ Unifolio                        4012    640  2 Dec 2026     ●
      ▸ Pricing call prep (chat)       88      2  28 Nov 2026    ●
      ▸ Unifolio planning notes (note)  –      –  15 May 2026    ○
   ▸ Tax 2026                        1210    122  30 Nov 2026    ●
▸ ● Writing                          9120   1840  yesterday      ●
▸ ○ Not in a space                   3211      –  today          ●
```
- Baum-Tabelle (§3.12) mit Einzug 16 px pro Ebene, Chevron 6 px. Jede Ordnerzeile hat rechts neben dem Namen ein **Partikelband** 80 × 8 px (Dichte der Einträge über die Zeit, violett aktiv / grau inaktiv, einlaufend von links → 09), das in der Spalte ENTRIES-Breite vorausgeht.
- Ebenen: Space → Projekt/Ordner → Conversation / Note / Datei. Icons: Gespräch `list`, Note `ask`, Datei `external`.
- Aktionen: „Make my folders“ (Primary; schlägt Ordner vor → Vorschau-Modal mit Liste „{n} folders for {m} entries“ und „Apply“/„Cancel“, danach Banner mit Undo), Kontextmenü pro Ordner (§3.20), Drag & Drop zum Verschieben (Ziel-Zeile Rahmen 1px weiss; ungültiges Ziel: Cursor `not-allowed`), Mehrfachauswahl → „Merge folders…“.
- Tastatur: `↑↓` bewegen, `→` aufklappen/erstes Kind, `←` zuklappen/Eltern, `Enter` öffnet im Inspector, `⌘↩` öffnet im Brain fokussiert, Typeahead.
- **Leer:** „No folders yet. cortex makes them from what you actually work on.“ + „Make my folders“. **Loading:** Lade-Linie unter dem Kopf. **Viele Daten:** virtualisiert; Ordner mit > 500 Kindern zeigen die ersten 200 + „Show {n} more“.

### 5.4 Lessons (You → Lessons)

```
YOU / LESSONS                                         [ New lesson ]
[ All | Active | Archived ]  [□ Violated in the last 7 days]  [ Cards | Table ]
┌─────────────────────────────┐ ┌─────────────────────────────┐
│ CRITICAL           41× · 2× │ │ HIGH               12× · 0× │
│ Before long renders, ask    │ │ Never use AI illustrations  │
│ first.                      │ │ on client websites.         │
│ corrected 3× · last 28 Nov  │ │ corrected 2× · last 2 Dec   │
│ ▪ Claude Code · 3 sources   │ │ ▪ Claude Code · 2 sources   │
└─────────────────────────────┘ └─────────────────────────────┘
```
- Karten: Raster mit 2–4 Spalten (Spaltenbreite min. 240, Abstand 12), Rahmen 1px `--line`, Padding 12. Kopf: Schwere-Badge (Kästchen H 14, `mono-s` VERSAL; CRITICAL Rahmen + Text `--lesson`, HIGH `--text`, MED `--text-2`, LOW `--text-3`), rechts „{triggered}× · {violated}×“ (Tooltip: „Used 41 times · broken 2 times“). Regel `title-s` 15/20 600. Meta `ui` `--text-label`. Critical-Karten haben links einen 2-px-Balken `--lesson` (pulsiert nicht in Listen).
- Tabellenmodus: Spalten RULE, SEVERITY, TRIGGERED, VIOLATED, LAST USED, SOURCE, STATUS.
- Hover: Rahmen `--line-strong`; Auswahl: Rahmen `--text` → Inspector (Lesson). Mehrfachauswahl → „Merge lessons…“ (Modal zeigt neue Regel als Entwurf, editierbar), „Archive“.
- „New lesson“ öffnet ein Formular im Inspector mit leeren Feldern MISTAKE, CORRECTION, RULE (Pflicht), APPLIES WHEN, NEVER WHEN, SEVERITY.
- **Leer:** „No lessons yet. They appear when you correct an AI.“ + Ghost „How lessons work“ (öffnet Learn). **Filter leer:** „No lesson was broken in the last 7 days.“

### 5.5 Inbox (Review → Inbox)

Eine Liste von Entscheidungen; jede Karte volle Breite, Padding 16, Rahmen 1px `--line`, 12 px Abstand.

| Typ | Kopf (`label`) | Inhalt | Aktionen (wörtlich) |
|---|---|---|---|
| Widerspruch | CONTRADICTION | alter und neuer Fact nebeneinander, je mit Datum, Quelle, Zitat | „Keep new“ · „Keep old“ · „Both are true“ · „Later“ |
| Space unsicher | WHERE DOES THIS GO? | Eintrag + Vorschlag „Business · 54% sure“ | „Business“ · „Other space ▾“ · „Leave unsorted“ |
| Entity-Merge | SAME THING? | „Unifolio“ ↔ „Uni-folio app“, je Anzahl Erwähnungen | „Same thing“ · „Different“ |
| Secret | HIDDEN SECRET | Typ (`api_key`), Fundstelle als Ausschnitt mit `‹secret:api_key›` | „Keep it hidden“ · „Remove it“ |
| Aufgabe | TASK? | erkannter Satz mit Ursprung | „Add task“ · „Not a task“ |
| Typ/Feld | TYPE? | „Lea Meier → Person“ mit Belegen | „Yes“ · „Change ▾“ · „No“ |

- Primäre Aktion links als Secondary-Button, die übrigen als Ghost. Nach Entscheidung kollabiert die Karte (Höhe → 0, `spring.section`) und ein Toast „Decided · Undo“ erscheint für 5 s.
- Tastatur: `J`/`K` nächste/vorige Karte, `1`–`4` wählen die Aktionen in Reihenfolge, `Z` = „Later“, `⌘Z` = Undo.
- Filter-Segment oben: `All · Contradictions · Spaces · Merges · Secrets · Tasks · Types` mit Zählern.
- **Leer:** „Nothing needs you. cortex decided nothing on its own.“

### 5.6 Spaces (Navigator → Spaces)

Tabelle: Griff (`drag`) · Farbe (Punkt 8 px, Klick → Palettenwahl mit 12 Punkten + „Custom…“) · NAME (Inline-Edit) · NOTES · RECORDS · AI ACCESS (Dropdown `None` / `Local only` / `All`) · DESCRIPTION · ⋯.
- Kopf-Aktion „New space“. Unter der Tabelle Hinweis `ui` `--text-label`: „AI access decides what may be sent to an AI for this space. None: never. Local only: only models on this Mac. All: any AI you set up.“
- Wechsel auf `All` bei einem Space, der als sensibel erkannt ist (Medical), öffnet ein Modal: Titel „Let any AI read Medical?“, Text „Health details of other people are still held back. Your own entries in Medical could be sent to {providers}.“, Buttons „Cancel“ / „Allow“.
- Löschen (⋯ → „Delete space…“): Modal „Delete {name}? Its {n} entries become unsorted. Nothing is forgotten.“ / „Delete space“.
- Sortieren per Drag (Zeile hebt sich nicht an, sondern eine 1-px-weisse Einfügelinie zeigt das Ziel) oder `⌥↑`/`⌥↓`.
- **Leer:** „No spaces yet. Spaces appear as your record grows, or make one now.“ + „New space“.

### 5.7 Timeline – „When you wrote“

Tabs: `When you wrote · Lifelines · Journal`. Die Timeline ist eine **geteilte Seite**: links die Diagramm-Spalte (Breite 560, Padding 24), rechts bleibt das Brain sichtbar und **nicht gedimmt** (Zone C restlich), damit Auswahl im Diagramm sofort im Gehirn leuchtet.

```
TIMELINE / WHEN YOU WROTE
When you wrote
What you wrote and when, by area and by what it holds. Choose a mark
or drag across a chart to light it in the brain.
EACH MONTH, BY SPEAKER                         ▪ you ▪ assistants ▪ other
 ▇
 ▇ ▇     ▇                  ▇ ▇
 ▇ ▇ ▇ ▇ ▇ ▇  ▇ ▇ ▇ ▇ ▇ ▇ ▇ ▇ ▇ ▇ ▇
 2024          2025            2026
LABELS OVER TIME            Label [ What it is ▾ ]
 ╱╲__ conversation   ── question   ── decision   ── idea   ── hub  ── concept
73 undated entries are not shown.
```
- Untertitel wörtlich: „What you wrote and when, by area and by what it holds. Choose a mark or drag across a chart to light it in the brain.“
- **EACH MONTH, BY SPEAKER:** gestapelte Monatssäulen über alle Jahre, drei Stapel „you“ (`--human`), „assistants“ (`--machine`), „other“ (`--quoted`); Säulenbreite = verfügbare Breite / Monate − 1 px Abstand, min. 2 px; Jahresachse `micro`; Legende rechts oben mit 6-px-Quadraten. Höhe 160.
- **LABELS OVER TIME:** Dropdown „Label“ (What it is = Kind, Space, Folder, Speaker); je Wert eine Linie (1 px, Palettenfarbe), Werte: conversation, question, decision, idea, hub, concept (bei Kind; weitere über „+ more“). Skala linear, Glättung 7 Tage. Höhe 140. Legende unter dem Diagramm, Klick auf Legendeneintrag blendet die Linie aus/ein.
- Fussnote `ui` `--text-label`: „{n} undated entries are not shown.“ (fehlt, wenn 0).
- Interaktion: Hover über eine Säule → UI-Tooltip „{month}: {you} you · {assistants} assistants · {other} other“, die Einträge des Monats glimmen im Brain. Klick = Auswahl; Ziehen über ein Diagramm = Brush (1-px-weisser Rahmen, Fläche `--hover-bg`) → alle Einträge im Bereich leuchten im Gehirn (→ 09), der Zeitraum wird für alle Ansichten gesetzt (Hilfetext §4.3), `Esc` löscht. Tastatur: Fokus auf Diagramm, `←→` wählt Monate, `⇧←→` erweitert.
- **Lifelines-Tab:** die Answer *Lifelines* (→ 09) als Seite: je Projekt eine Zeile H 20, Name links (Breite 160), Linie mit Dichte rechts, Achse oben; Klick → Projekt im Inspector. **Journal-Tab:** §5.27.
- **Leer:** „Nothing dated yet.“ **Laden:** Achsen stehen, Säulen wachsen von unten (→ 09), Lade-Linie.

### 5.8 Recall Log (You → Recall Log)

```
YOU / RECALL LOG
Today: 41 reads · Claude Code 29 · Cursor 12 · avg 182 ms · 3 marked helpful
[ All clients ▾ ]  [ Today | 7 days | 30 days | All ]  [ Search queries ]
TIME   CLIENT        QUERY / TASK                       GAVE          TOKENS  MS   HELPFUL
19:02  Claude Code   fix the render queue timeout        3 L · 2 N     1,840   171  [✓][✗]
```
- Spalten: TIME, CLIENT, QUERY / TASK (1 Zeile, Ellipse), GAVE („{l} L · {n} N · {d} D“ = Lessons, Notes, Dead Ends; Tooltip ausgeschrieben), TOKENS, MS (über 300: Zahl `--text` + Tooltip „Over budget“), HELPFUL (zwei 20 × 20 Icon-Toggles; gewählt = weiss gefüllt).
- Zeile aufklappen (`→` oder Klick auf Chevron): zeigt den exakt gelieferten `<cortex_memory>`-Block in `mono` 10/14, Rahmen `--line`, mit Quellen-Chips; Button „Copy“.
- **Leer:** „No AI has read your record yet. Connect one in Settings → AI agents.“ + „Open Settings“.

### 5.9 Your AI / Ask (Zone D2, `⌘J`)

```
Your AI                [ claude-sonnet ▾ ] [□ + world knowledge] [×]
[ Chat | Actions ]
YOU · 19:02
Show me everything about my thesis from last spring
YOUR AI · claude-sonnet · 19:02
… [1] [2]
Opened: Anatomy · 1 Mar – 31 May 2026 · 214 entries   Undo
──────────────────────────────────────────────────────
[ Ask your record, or tell the window what to show   🎙 ↩ ]
```
- Kopf H 32: Titel „Your AI“ (`ui` 500), Modell-Dropdown (H 20, Liste der eingerichteten Modelle mit Kennzeichen „local“), Schalter „+ world knowledge“ (aus = nur Gedächtnis), Close.
- Tabs „Chat“ / „Actions“. **Actions** listet jede Fenster-Aktion der KI (Zeit, Satz, Ansicht, „Undo“); rückgängig gemachte Aktionen durchgestrichen `--text-3`.
- Eingabe unten: Textfeld (§3.6) mit Platzhalter „Ask your record, or tell the window what to show“, Mikrofon-Icon (lokales Whisper; während Aufnahme Icon `record` in `--danger` und Text „Listening… press Esc to stop“), Senden `↩`, Zeilenumbruch `⇧↩`, Verlauf mit `↑` (wenn Feld leer).
- **Leer (neuer Chat):** drei Vorschlags-Zeilen (Ghost, je eine Zeile): „What is my rhythm?“, „Show me everything about my thesis from last spring“, „When did I first raise this idea?“ und Text `ui` `--text-label`: „Answers come from your record. Every change to this window can be undone.“
- **Nicht eingerichtet:** „No AI is set up. You can still search with ⌘K.“ + „Set up an AI“. **Budget erreicht:** Eingabe disabled, Text „This month's budget is used up. It resets on {date}.“ + Ghost „Change budget“. **Space nur lokal:** Hinweis unter der Antwort „Medical was left out: it is local only.“
- Nachrichten §3.15, Quellen §3.16, Banner §3.11.

### 5.10 Memory Inspector (You → Memory)

```
YOU / MEMORY
What does the AI know about  [ Unifolio            ▾ ]   Project · 4,012 mentions
FACTS · 18                                         [ Active | All ]
  Unifolio – charges – per seat            since Oct 2026   active     ✎ ⌫
  Unifolio – charges – per project   Mar 2025 – Oct 2026   superseded
  ▕▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▕▔▔▔▔▔▔▔▔  ← Gültigkeits-Balken (valid_from–valid_to)
NOTES · 3   LESSONS · 2   PREFERENCES · 1   DECISIONS · 4   DEAD ENDS · 2
GIVEN TO AIs · 41× in 30 days                       Open Recall Log
```
- Entity-Auswahl: Dropdown mit Suche (Personen, Projekte, Tools, Konzepte), Typ und Erwähnungen rechts.
- FACTS: Zeilen H 28: Subjekt – Relation – Objekt (`ui-l`), Gültigkeit (`mono-s`), Status-Badge (`ACTIVE`, `SUPERSEDED` (`--text-3`), `DISPUTED` (Rahmen `--text`), `RETRACTED` durchgestrichen); darunter ein 2-px-Gültigkeitsbalken auf gemeinsamer Zeitachse. Aktionen je Zeile: Edit (Inline, erzeugt neuen Fact, alter wird `superseded`), Forget (Modal).
- Übrige Sektionen als Listen mit Link in den jeweiligen Bildschirm.
- **Leer:** „Choose something to see what your AIs know about it.“ **Nichts bekannt:** „Your AIs know nothing about {name} yet.“

### 5.11 Directions & Dead Ends (Lab → Directions)

```
LAB / DIRECTIONS
[ Open | Tested | Held | Failed | Dropped | All ]          [ Add a direction ]
DIRECTIONS · 31                              DEAD ENDS · 12
┌─────────────────────────────────────┐     ┌──────────────────────────────┐
│ What if pricing were per seat?      │     │ Survey for the thesis         │
│ HYPOTHESIS · first 12 Oct 2026 ●    │     │ won't get enough answers      │
│ ○──●──●──◆  3 attempts · HELD       │     │ 9 May 2026 · 2 sources        │
│ [ Record outcome ] [ Prove this idea ]│   └──────────────────────────────┘
└─────────────────────────────────────┘
```
- Zwei Spalten (60 % / 40 %), bei < 900 px Inhaltsbreite untereinander.
- Direction-Karte: Aussage `title-s`; Meta `mono-s` VERSAL-Kind (`HYPOTHESIS`, `IDEA`, `QUESTION`, `PLAN`) · „first {date}“ + Siegel des ersten Ledger-Eintrags; Lebenslinie 200 × 8: Kreis hohl = Idee, Punkte = Versuche, Raute = Outcome (Farbe nach Status: open `--text-2`, tested `--text`, held `--ok`, failed `--danger`, dropped `--text-3`); Status-Wort `mono-s`. Aktionen: „Record outcome“ (Modal: Ergebnis `Held | Failed | Tested | Dropped`, Text, Belege; Hinweis „This adds a new dated entry. The idea itself stays unchanged.“), „Prove this idea“ (Proof-Dialog, §5.36).
- Dead-End-Karte: Aussage, „Reason: …“ (`ui-l` `--text-2`), Datum, Belege. Rahmen 1px gestrichelt `--line-strong` (Sackgassen sind „Gold“, aber sichtbar anders).
- **Leer:** Directions „No open ideas found yet. Ideas appear when you write ‘what if’ or ‘we should’.“; Dead Ends „No dead ends yet. Failed attempts are kept here with their reason.“

### 5.12 Ledger (Files → Ledger)

```
FILES / LEDGER                                   [ Verify ledger ] [ Amend… ]
[ Day ▾ ] [ Author: All ▾ ] [ Op: All ▾ ]  [ Jump to #… ]     48,211 entries
SEQ     SEALED            CLAIMED      AUTHOR   OP     SEAL  CONTENT                      HASH
── 1 Dec 2026 · block sealed · fingerprint 9f3a…c21e · ● STAMPED ─────────────────────────
48211   01 Dec 23:58:02   =            human    add    ●     note mit dem Ende des …      7c1e…a0
48210   01 Dec 23:41:17   12 Mar 2024  machine  add    ○     Panel data would let …        e09b…11
```
- Durchgehend `mono` 10/14, Zeilen H 22, keine Zeilenlinien, nur Tagestrenner: Zeile H 28 mit `mono-s` `--text-2`: „── {date} · block {open|sealed|stamped} · fingerprint {short} · {siegel} {STATUS} ──“.
- Spalten: SEQ, SEALED (`DD MMM HH:mm:ss`), CLAIMED (`=` wenn gleich, sonst Datum in `--text-2` und hohles Siegel), AUTHOR (`human`/`machine · client`/`quoted`/`system`), OP (`add`/`amend → #48001`/`tombstone`/`outcome → #…`), SEAL, CONTENT (1 Zeile; Tombstone: „forgotten“ `--text-3`), HASH (gekürzt, Klick kopiert ganz).
- Kein Bearbeiten. Auswahl einer Zeile → Inspector (Record) mit „Amend…“ (öffnet Editor mit Original als Vorlage; Speichern erzeugt neuen `amend`-Eintrag).
- **Verify ledger:** Modal mit Fortschritt pro Tag als Raster aus 8 × 8-Quadraten (grün `--ok` = ok, rot `--danger` = Bruch, hohl = offen), darunter „{n} days checked · all green“ oder „Chain broken on {date} at #{seq}. Entries after it cannot be trusted until you restore a backup.“ + „Show“ + „Export report“.
- Gebrochene Zeilen: SEAL rot, ganze Zeile mit 2-px-Balken `--danger` links.
- `Jump to #…`: Eingabe einer Sequenznummer, `↩` scrollt hin und markiert die Zeile 1,2 s.
- **Leer:** „Your ledger starts with your first entry.“ **Viele Daten:** virtualisiert, 1 Mio. Zeilen flüssig.

### 5.13 + Add und Schnellerfassung

- **+ Add** (Menü unter dem Nav-Eintrag, §3.20-Stil): „New note ⌘N“, „Quick capture ⌥⌘K“, „Import a file… ⇧⌘I“, „Bring in…“, „Request an Export ▸ ChatGPT / Claude / Gemini“, „Save a link…“, „Record a meeting…“, „New canvas“, „New collection“.
- **Schnellerfassung** (globaler Hotkey `⌥⌘K`, eigenes randloses Fenster): 560 × 44, zentriert im oberen Drittel des aktiven Monitors, Rahmen 1px `--line-strong`, Fläche `--bg`, Eingabe `title-s` 15 px 400, Platzhalter „Capture a thought · note … · new note Title“, rechts Mikrofon-Icon und `↩`. Darunter die Verlaufslinie. Präfix `note ` → Zeile 2 zeigt „Adds to today's daily note“; `new note ` → „Starts a new note“; sonst „Saved as an entry and sorted“. `↩` speichert, Fenster schliesst mit Toast-ähnlicher Bestätigung „Sealed · 19:02“ (1 s) direkt im Feld; `Esc` verwirft (bei Text: zweites `Esc`). Sprache: Mikrofon oder `⌥` halten; Live-Transkript im Feld in `--text-2`. Fehler: „Could not save. Your text is kept here.“ (Text bleibt).

### 5.14 Write-Editor

- Zone C wird Editor-Seite; Spalte max. 720 breit, linksbündig mit 48 px Rand, Titel-Eingabe `title` 18/24 600, Text `edit` 14/24. Oben Leiste H 32: „{folder} / {title}“, Status `mono-s` („Saved · 19:02“, „Saving…“, „Not saved · disk full“), Segment `Write | Outline` (Outliner-Modus, Blöcke mit 16 px Einzug pro Ebene, `Tab`/`⇧Tab`), „Done“ (`⌘↩`).
- `[[` öffnet ein Popover (§3.4-Liste, 360 breit) mit Notes; `↩` setzt den Link. `#` schlägt Tags vor. Agent-Vorschläge (Links/Tags) erscheinen nicht im Text, sondern rechts am Rand als Ghost-Zeilen „Suggested link: …“.
- Jede Speicherung schreibt die Markdown-Datei und einen `amend`-Eintrag; der Inspector zeigt HISTORY. Externe Änderung (Obsidian) während der Bearbeitung: Banner „This note changed outside cortex.“ + „Show both“ / „Keep mine“.
- Leer (neue Note): Platzhalter „Untitled“ und „Write, or type [[ to link a note.“

### 5.15 Table builder (Numbers)

Panel ersetzt im Bereich Numbers die lens (gleiche Masse, Kopf „table builder“). Sektionen:
1. **START FROM** – drei Vorlagen-Zeilen (Ghost): „Month × Folder“, „Speaker × Time“, „Project × Intent“.
2. **AXES** – „Across“ + „Order“, „Down“ + „Order“ (Dropdowns: Time, Folder, Project, Hub, Source, Speaker, beliebiger Tag), Ghost „Swap across and down“.
3. **SHOW OR HIDE** – Segment `Columns | Rows`, darunter die Werte als Checkbox-Zeilen mit Anzahl, Ghost „Show all“.
4. **WHAT SHOWS** – Colour, Size, Filter (dritte Eigenschaft).
5. **FORM** – Segment-Gruppen `Table · Columns · Bars` / `Heatmap · Waves · Dots`; bei Waves zusätzlich Segment `Linear | Log` und Slider „Smoothing“.
6. **ANSWERS** – wie §5.1.
Darunter MERGE AND FOLD, SAVED TABLES, Export wie §5.1. Die Tabelle selbst wird im Canvas gezeichnet (→ 09); Form „Table“ nutzt die Daten-Tabelle §3.12. Leer: „Choose what goes across and down.“

**Checkbox (§3.29):** 10 × 10, Rahmen 1px `--line-control`; an: Fläche `--active-bg` mit 6-px-Haken `--active-fg`; gemischt: 6 × 2 Balken; Zeile klickbar, `Space` schaltet, `role="checkbox"`.

### 5.16 VIEW-Drawer (Themes & Palettes, Darstellung)

Kopf „VIEW“ + ×. Sektionen (Versal-Header, einklappbar):
- **APPEARANCE:** Dropdown „Colour theme“: Original, Graphite, Pine, Ember, Paper, High Contrast.
- **DATA COLOURS:** Liste der 7 Paletten, Zeile H 24: Name links (`ui`), Farbstreifen rechts (§3.27); gewählte Zeile mit Rahmen 1px `--text`. Reihenfolge: Default, Lava, Ocean, Forest, Aurora, Mono, Sunset. `↑↓` + `↩` wählen.
- **FORM:** Slider „Anatomy ↔ Layout“ (wie stark die Gehirnform das gewählte Layout überlagert; 0 % = reine Anatomie, 100 % = reines Layout der Form, → 09); „Order“ (Oldest first, Newest, Size); Schalter „Table builder“, „Notes“, „Record“, „cortex's own chats“ mit Anzahl rechts (`mono-s`, z. B. `214`).
- **GROUPS:** „Group by“ (Folder, Space, Project, Kind, Speaker), „Layout“ (Spheres, Shells, Clusters, Grid), „Split“, „Labels“ (What it is / Auto), Slider „Limit relation“ (Mindestgewicht gezeigter Links), Schalter „Hide unsorted“.
- **MOTION:** Segment `Full | Calm | Off`, Schalter „Turning“ (langsame Eigendrehung), Slider „Speed“ (%).
- **DRAWN:** Schalter „Links“, Slider „Brain outline“ (%), Slider „Point size“ (%), Slider „Glow“, Segment Labels `Many | Few | None`, Schalter „Film grain“, Schalter „Performance mode“, Schalter „Sound“ + Slider „Volume“.
Alle Änderungen wirken live und werden in `settings.ui.view` gespeichert.

### 5.17 Learn – Talk to it und Tutorial

Tabs `Tutorial · Cards · Shortcuts`. **Tutorial** lädt die eingebaute Demo-Akte in einem abgetrennten Modus (Boxed Label „TUTORIAL · DEMO CORPUS“, echte Akte unberührt). Links Schrittliste (Breite 240, Schritt-Zeilen H 28, erledigt = gefülltes Quadrat), rechts Brain + Your AI offen. Jeder Schritt zeigt den Satz als Ghost-Button „Try it“ (tippt den Satz in Your AI) und erklärt in einem Satz, was passiert:
1. „Show me everything about my thesis from last spring“ – „The entries light up, and the period applies to every view.“
2. „Make a table of projects by month“ – „The table builder opens with both axes set.“
3. „When did I first raise this idea?“ – „The answer names the entries it used and shows them.“
4. „This is wrong, it should say 400, not 4,000“ – „The entry is corrected. The first wording stays in the history.“
5. „These two folders are the same project“ – „They merge. One word undoes it.“
6. „Bring my notes up to date“ – „Notes with newer entries are refreshed, each naming its sources.“
Abschluss: „You’ve tried everything. Undo works on all of it.“ + „Leave the tutorial“. **Cards:** Lernkarten (Studio) mit Vorderseite `title-s`, „Show answer“ (`Space`), Bewertung `Again · Hard · Good · Easy` (`1`–`4`); leer: „No cards due.“ **Shortcuts:** Tabelle §7.

### 5.18 Looking back (You → Looking back, Selbsterkenntnis)

Kopf „Looking back“, Untertitel: „What have I thought over time, and what keeps coming back? A look at your own thinking, not a medical or psychological service.“ Drei Sektionen DRIFTS, BREAKS, COMEBACKS; jede Zeile: Thema, Zeitraum, Satz (`ui-l`), 2 Belege als kursive Zitate „You: "…" · {date}“, „Look“ (Brain). Leer: „Not enough time has passed to see patterns. Come back after a few months.“

### 5.19 Command Palette (`⌘K`)

Komponente §3.21. Abschnitte: „ANSWER FROM YOUR RECORD“ (bei Fragen: erste Antwortzeile + „Ask your AI ⌥↩“), „VIEWS“, „ACTIONS“, „NOTES“, „ENTRIES“, „FOLDERS“, „TAGS“. Präfixe: `>` nur Befehle, `/` Ansichten, `#` Tags, `@` Personen/Entities, `?` Frage. Leer (ohne Text): „RECENT“ (5) und „SUGGESTED“ („Open Today“, „Verify ledger“, „Bring in…“). Keine Treffer: „Nothing found for “{q}”. Press ⌥↩ to ask your AI.“ Fehler: „Search is unavailable. The index is rebuilding.“

### 5.20–5.30 Superset-Bildschirme (Phase 8–9, Logik → 02)

Alle als Seiten (§4.6) mit Seitenkopf, Tabs und denselben Komponenten:
- **5.20 Canvas (Whiteboard, Navigator → Canvases):** unendliche Fläche, Raster 16 px aus 1×1-Punkten `--line-soft`; Karten 240 breit, Rahmen `--line`, Titel `ui` 500 + 3 Zeilen Auszug; Gruppen-Rahmen 1px gestrichelt mit Versal-Label; Pfeile 1px `--text-2`, Spitze 6 px, werden echte Links (Toast „Linked“). Werkzeugleiste unten zentriert H 32 (Select, Card, Group, Arrow, Text). Leer: „Drag notes here, or ask your AI to lay out a project.“
- **5.21 Collections:** Typ-Auswahl links (Liste mit Zählern), Layout-Segment `Table · Board · Calendar · Gallery · List`; Vorschläge der KI als Ghost-Werte mit „✦“ und Beleg-Chip, Annahme per `↩`. Leer: „No {type} yet.“
- **5.22 Studio (Lab → Studio):** Auswahl-Zeile „From: {selection}“, Kacheln (Rahmen `--line`, 160 × 96) „Audio briefing“, „Mind map“, „Cards“, „Quiz“, „Timeline“, „Report“, „Outline“; jede mit Schätzung vor dem Start („~2 min · local“) und Fortschritt (Lade-Linie). Ergebnisse als Liste mit Quellen.
- **5.23 Research (Lab → Research):** Eingabe H 44 „Ask with your record and the web“; Antwort in zwei getrennten Spalten-Blöcken „FROM YOUR RECORD“ / „FROM THE WEB“ (Web-Chips gestrichelt), Markierungen als Badges `KNOWN`, `NEW`, `CONTRADICTS A DECISION`, `HIT A DEAD END`; „Save as note“. Offline: „The web part needs a connection. Your record part still works.“
- **5.24 Reader & Daily Review:** Bibliothek (Liste), Lesespalte 640 breit `body` 13/20 (Reader-Typo, Silbentrennung), Markieren = Auswahl + `H` (Hintergrund `rgba(123,92,255,.28)`), Randnotizen rechts. Daily Review (Review → Daily Review): eine Karte pro Highlight mit „Since then you wrote:“ + 2 verwandte Einträge; „Keep · Snooze · Done“. Leer: „Nothing to review today.“
- **5.25 Meetings:** Aufnahme-Leiste H 40 oben: roter Punkt `--danger` 8 px, Zeit `mono`, Text „Recording · tell everyone in the meeting“, „Stop“. Danach Transkript mit Sprecher-Labels (`label`-Stil), Zusammenfassung, DECISIONS, TASKS; Kalendertermin oben verlinkt.
- **5.26 Tasks (Review → Tasks):** Segment `Today · Soon · Someday`, Zeilen mit Checkbox, Text, Fälligkeit `mono-s`, Ursprungs-Chip. Vorgeschlagene Aufgaben nur über Inbox. Leer: „Nothing due today.“
- **5.27 Journal (Timeline → Journal):** Tagesansicht, Datum `title`, Spalten „Thought · Asked · Read · Decided“, optional Stimmung (5 Segment-Buttons ohne Emojis: `1–5`), Fotos als 96-px-Raster, Ort als Text; „On this day“ (1/2/5 years ago).
- **5.28 Screen Memory (Files → Screen Memory, Standard aus):** grosser Schalter-Satz „Screen Memory is off. Nothing is captured.“ + „Turn on…“ (Modal mit Ausschlussliste, Intervall `10 s | 30 s | 60 s`, Löschfrist `7 | 30 | 90 days`). An: Liste der Aufnahmen, Pause-Knopf, Ausschlussliste (Passwort-Manager, Banking, private Fenster vorgewählt).
- **5.29 Publish:** Auswahl der Notes (Checkbox-Baum), Vorschau im CORTEX-Look, Schalter „Add a date proof to each page“, „Export site…“.
- **5.30 Sync:** Ordnerwahl („iCloud Drive“, „Choose folder…“), Status je Gerät (Name, zuletzt, `mono-s`), Konflikte als Liste „Two versions kept“ mit „Compare“.

### 5.31 Settings (`⌘,`)

Seite mit linker Unternavigation (Breite 180, Zeilen H 24) und Inhalt (max. 640). Unterseiten und Kerninhalte:
- **General:** Sprache, Start bei Anmeldung, Menüleisten-Symbol, Demo corpus („Remove demo corpus“).
- **Appearance:** Theme, Palette, „Colour-blind safe colours“, „Follow system“, Motion, UI-Grösse `100% | 112% | 125%`.
- **What can leave this Mac:** Liste aller Wege (AI providers, Timestamps, Backup, Proxy, Browser extension, Sync, Research web) je mit Status `OFF`/`ON` (`mono-s`) und Schalter; Kopftext „Every way out is off until you turn it on.“
- **Ledger & Timestamps:** Siegel-Uhrzeit, Schalter „OpenTimestamps“, „RFC 3161“ + Dienst-Dropdown, „Verify ledger“, letzter Stempel.
- **Sources:** Quellenliste wie §5.39 mit Watch-Schalter, Ausschlussregeln.
- **AI providers & keys:** Anbieter-Zeilen mit Key-Feld (§3.6, Schlüsselbund), „Test“, Training-Opt-out-Status.
- **Models:** Dropdowns je Aufgabe (Extraction, Chat, Embeddings), Modus `Subscription | Local | No AI`.
- **Budgets & costs:** Monatsobergrenze (Pflicht bei Pay-as-you-go), Verbrauchsbalken §3.26, Verlauf.
- **AI agents (MCP, Hooks, Proxy):** Tabelle Agent · Connected · Allowed · Last read; „Copy Config“, „Copy a Question“, Hooks-Schalter, Proxy-Schalter mit Port `7777` und Statistik pro App.
- **Permissions:** Matrix Client × Space mit Dropdown `Read | Write | None`.
- **Vault folder, Encryption, Backup & export, Shortcuts (editierbar), Privacy (Screen Memory), Sync, Plugins, About** (Version, „Check for updates“, „Open-source licences“, „Never training“-Erklärung: „cortex sells nothing and sends nothing for training.“).

### 5.32 Set-Up-Bildschirm (erster Start)

Vollfenster ohne Zonen, Inhalt 560 breit zentriert. Wortmarke, Titel „Set up cortex“, Liste „This will install:“ mit Zeilen (Kästchen-Glyph + Text): „A background service that keeps your record“, „An empty, private record on this Mac“, „Local servers for MCP and the API (127.0.0.1 only)“, optional mit Schaltern: „The cortex command“, „Claude Code hooks“, „Chrome extension“. Darunter „AI AGENTS FOUND“: je Zeile Name (z. B. „Claude Code“, „Cursor“), Pfad `mono-s`, Schalter. Primary „Set Up“, Ghost „Show what changes“ (Diff je Config). Fortschritt danach als Zeilen mit Lade-Linie und ✓.

### 5.33 Bring-in-Hub (Files → Bring in)

Liste gefundener Quellen, Zeile H 48: Name, Ort `mono-s`, geschätzte Menge („~12,400 entries · ~6 min“), Aktionen „Bring it in“ (Secondary) · „Keep it out“ · „Later“ (Ghost). Notiz-Quellen zusätzlich Segment „Whose words? `Mine | Mixed | Others’`“. Abschnitt „REQUEST AN EXPORT“: ChatGPT, Claude, Gemini je „Open export page“ + Status „Watching Downloads…“. Leer: „No sources found. Drop a file or folder here.“

### 5.34 Onboarding

Nach Set Up: Schritt 1 Quellen (Bring-in-Hub kompakt), Schritt 2 KI-Modus (`Use my AI subscription | Local | No AI`), Schritt 3 Start. Kopfsatz: „The earlier your record runs, the more you can prove.“ Danach wechselt die App ins Brain, die Geburts-Animation läuft (→ 09), Canvas-Status „Living files are loading.“

### 5.35 Menüleisten-Menü (Statussymbol)

Symbol: 16 × 16 Template-Bild (Gehirn-Kontur), bei Record Live gefüllter Punkt, bei Pause hohl. Menü (natives NSMenu): „Record Live“ (Häkchen, `⌥⌘R`) · Statuszeile deaktiviert („No AI running now“ / „Running: embedding 1,204 / 9,880“) · Trenner · „Quick Capture ⌥⌘K“ · „Request an Export ▸ ChatGPT / Claude / Gemini“ · „Pause Screen Memory“ (nur wenn an) · Trenner · „Open cortex“ · „Quit cortex and Stop Recording“.

### 5.36 Proof-Dialog und Proof-Zertifikat (PDF)

Dialog (Modal 440): Titel „Prove this entry“, Siegel 24 px + Status, Segment „Include the text | Prove without the text“, Hinweis „Other entries of that day stay hidden.“, Primary „Save proof…“ → `proof-{seq}.zip`. **PDF** A4 hochformat, schwarzer Grund (Variante „Print version“ weiss): oben Wortmarke 14 pt, Titel „Proof of first“ 28 pt; Siegel 64 px; Felder in Versal-Labels + Mono-Werten: ENTRY (#seq), SEALED AT, CLAIMED AT, AUTHOR, CONTENT HASH, MERKLE ROOT, FINGERPRINT, OPENTIMESTAMPS (Status + Bitcoin-Block), RFC 3161 (Dienst + Zeit); optional der Text in einem 1-px-Rahmen; unten „Check it yourself: cortex-verify proof-{seq}.zip“ und QR-Code (nur Fingerprint, nie Inhalt), Ränder 20 mm, Linien 0,5 pt.

### 5.37 Activity (Job-Monitor)

Popover 360 × max. 480 von der Activity-Ikone: Jobs als Zeilen (Typ, Quelle, Fortschritt §3.26, ETA `mono-s`, Pause/Abbrechen). Kopf „ACTIVITY“, unten „Pause all“. Fehler-Job: Text + „Retry“ + „Details“. Leer: „Nothing is running.“

### 5.38 Sperrbildschirm

Vollfläche `--z-lock`, Mitte: Wortmarke, „cortex is locked“, Primary „Unlock with Touch ID“, Ghost „Use password“. Fehler: „Touch ID didn’t match. Try again or use your password.“

### 5.39 Files (Quellen & Dokumente)

Tabs `Sources · Documents · Reader · Meetings · Screen Memory · Ledger`. Sources: Tabelle Name, Kind, Entries, Last import, Watch (Schalter), Status (`LIVE`, `IDLE`, `ERROR`); Aktionen „Bring in…“, „Import a file…“. Documents: Dateien mit Seitenzahl, OCR-Status. Leer: „No sources yet.“ + „Bring in…“.

---

## 6. Menüleiste der App

| Menü | Einträge (Kürzel) |
|---|---|
| **cortex** | About cortex · Check for Updates… · Settings… `⌘,` · Record Live `⌥⌘R` · Lock cortex `⌃⌘L` · Services · Hide cortex `⌘H` · Hide Others `⌥⌘H` · Show All · Quit cortex `⌘Q` · Quit cortex and Stop Recording `⌥⌘Q` |
| **File** | New Note `⌘N` · Quick Capture `⌥⌘K` · New Canvas · New Collection · Open Note… `⌘O` · Open Recent ▸ · Import… `⇧⌘I` · Bring In… · Request an Export ▸ (ChatGPT…, Claude…, Gemini…) · Export ▸ (Notes as Markdown…, Everything as ZIP…, This View as PNG… `⇧⌘E`, as SVG…, Counts as CSV…) · Prove This… `⇧⌘P` · Verify a Proof… · Close Window `⌘W` |
| **Edit** | Undo {action} `⌘Z` · Redo `⇧⌘Z` · Cut · Copy · Paste · Select All · Copy Link `⇧⌘C` · Find in View… `⌘F` · Ask or Search… `⌘K` · Amend Entry… · Mark as Not Mine… · Forget… `⌘⌫` · Start Dictation · Emoji & Symbols |
| **View** | Brain … Learn `⌘1`–`⌘9` · Form ▸ (Anatomy `1`, Grid `2`, Ribbon `3`, Wheel `4`, Spheres/Shells `5`, Clusters `6`, Folders `7`) · 2D `⇧2` · 3D `⇧3` · Answers ▸ (alle 18) · Table Builder `⌥⌘T` · Themes ▸ (6) · Palettes ▸ (7, mit Farbstreifen-Bild) · Motion ▸ (Full, Calm, Off) · Show lens `⌥⌘L` · Show Inspector `⌥⌘I` · Show Your AI `⌘J` · Show View Panel `⌥⌘V` · Show Sidebar `⌃⌘S` · Lessons Overlay `L` · Focus on Selection `F` · Canvas Only `⇧⌘F` · Enter Full Screen `⌃⌘F` · Present on Other Display `⌥⌘P` |
| **Window** | Minimize `⌘M` · Zoom · Activity `⌥⌘A` · Bring All to Front |
| **Help** | cortex Help (öffnet Learn) · Keyboard Shortcuts `⌘/` · Tutorial: Talk to It · What Can Leave This Mac · Verify Ledger… · Open-Source Licences · Show Logs in Finder |

## 7. Tastenkürzel (vollständig)

| Kürzel | Wirkung | Kontext |
|---|---|---|
| `⌘K` | Ask or search / Command Palette | global im Fenster |
| `/` | Suchfeld fokussieren | ausser in Textfeldern |
| `⌘F` | Find in view | Brain, Numbers |
| `⌘J` | Your AI ↔ Inspector | global |
| `⌥⌘K` | Schnellerfassung | systemweit |
| `⌥Space` | Launcher (Phase 8) | systemweit |
| `⌘1`–`⌘9` | Bereiche Brain … Learn | global |
| `1`–`7` | Formen | Canvas-Fokus |
| `⇧2` / `⇧3` | 2D / 3D | Canvas-Fokus |
| `F` | Fokus auf Auswahl | Canvas |
| `L` | Lessons-Overlay | Canvas |
| `E` | Auswahl bearbeiten | Inspector |
| `Space` (halten) | Kamera drehen | Canvas |
| `←↑→↓` | Punkt-Navigation | Canvas |
| `Esc` | zurück / Auswahl lösen / schliessen | überall |
| `⌘Z` / `⇧⌘Z` | Undo / Redo (auch KI-Aktionen) | ausserhalb Textfeldern |
| `⌘R` | neue Einträge zeigen | Brain |
| `J` / `K`, `1`–`4`, `Z` | Inbox-Navigation | Inbox |
| `⌘N`, `⌘E`, `⌘↩` | neue Note, in Write öffnen, fertig | global / Write |
| `⌥⌘L`, `⌥⌘I`, `⌥⌘V`, `⌃⌘S` | lens, Inspector, View-Drawer, Sidebar | global |
| `⌘,` | Settings | global |
| `⌘/` | Tastenkürzel-Übersicht | global |

Alle Kürzel sind in Settings → Shortcuts änderbar; Konflikte werden beim Speichern angezeigt („Already used by {action}“).

## 8. Barrierefreiheit

1. Jede Funktion ist per Tastatur erreichbar; Tab-Reihenfolge A → B → C-Overlays → D; sichtbarer Fokus (§2.6).
2. VoiceOver-Labels (Auswahl): Nav „Brain“, „Navigator, 8 folders“; Canvas `role="application"` mit `aria-label` „Brain, {form}, {n} entries. Use arrow keys to move between points.“; Punkte werden beim Fokus als „{excerpt}, {date}, {space}, {authorship}, {seal}“ angesagt; Slider „Arrangement“; Siegel laut §3.18; Quellen-Chips „Source {n}: {excerpt}, {date}“; Banner `role="status"`.
3. Kontraste geprüft (§2.1, §2.2): Lesetext ≥ 4,5 : 1, Steuerrahmen ≥ 3 : 1, Datenfarben ≥ 3 : 1; automatischer Test.
4. Farbe nie allein (§2.3.2 Regel 7); Lessons zusätzlich mit Form; Siegel mit Wort.
5. Bewegung: macOS „Bewegung reduzieren“ → Motion Off; „Transparenz reduzieren“ ändert nichts (keine Transparenzflächen); „Kontrast erhöhen“ → Theme-Vorschlag High Contrast per Banner.
6. Trefferflächen ≥ 24 px oder Abstand nach WCAG 2.5.8; Textgrössen über „UI-Grösse“ skalierbar (100/112/125 %) ohne Layoutbruch.
7. Jede Canvas-Ansicht hat eine Text-Alternative: die Klartext-Antwort und „Export counts“ als Tabelle.

## 9. Lokalisierung

- Alle Texte in `app/src/i18n/en.json` (Quelle) über ICU MessageFormat, Schlüssel nach Ort (`sidebar.nav.brain`). Plural-Regeln über ICU (`{count, plural, one {# entry} other {# entries}}`).
- Weitere Sprachen später (Deutsch zuerst); Layout verträgt +40 % Textlänge: Buttons wachsen, Labels brechen nie in Segment-Buttons (stattdessen Tooltip mit vollem Text und Kürzung mit …).
- Zahlen, Daten, Zeiten über `Intl` mit der gewählten Sprache; Zeitstempel im Ledger immer ISO-nahe in Mono und zusätzlich UTC im Tooltip.
- Versalien nur per CSS; Tastenkürzel über `event.code`, damit Schweizer/Deutsche Tastaturen funktionieren; Anzeige der Kürzel mit den Symbolen der aktiven Tastatur.
- Inhalte in fremden Schriften und RTL siehe §3.25; UI bleibt LTR.

## Tests & Abnahme

1. Alle Tokens aus §2.1 existieren als CSS-Variablen; ein Test vergleicht die Liste mit `tokens.css`.
2. Kontrast-Test: `--text`, `--text-2`, `--text-label` ≥ 4,5 : 1 in allen 6 Themes; `--line-control` ≥ 3 : 1.
3. Paletten-Test: Default, Lava, Ocean, Forest, Aurora, Sunset haben paarweise ΔE2000 ≥ 8; jede Farbe ≥ 3 : 1 gegen Original-Hintergrund.
4. Nachbarschafts-Test: 200 zufällige Graphen, benachbarte Gruppen ΔE ≥ 12 in jeder Palette ausser Mono.
5. Ink-Werte für Default, Lava und Forest auf Paper entsprechen exakt §2.3.3.
6. Kein Element hat `border-radius ≠ 0` ausser Datenpunkten, Siegel und Aufnahme-Punkt (DOM-Scan).
7. Kein `box-shadow` ausser dem inneren Fokusring auf weissen Flächen (DOM-Scan).
8. Fenster startet mit nativer Titelleiste, Titel „cortex — Brain“ und Ampel-Knöpfen; Menüleiste zeigt cortex · File · Edit · View · Window · Help.
9. Zonenbreiten bei 1440 × 900: A 200, B 164, D 268 bzw. D2 300 (Screenshot-Messung ± 0 px).
10. Bei 1000 px Breite überlagern D/D2 den Canvas statt ihn zu verkleinern.
11. Bei 900 px Breite ist die Sidebar eine 48-px-Rail; Hover klappt sie als Overlay auf.
12. Fenster kann nicht kleiner als 880 × 560 werden.
13. Sidebar-Navigation zeigt exakt: Brain, Navigator, Numbers, Timeline, You, Lab, Review, Files, Learn, + Add; `⌘1`–`⌘9` öffnen sie.
14. Mini-Gehirn erscheint ab 760 px Fensterhöhe unten in der Sidebar, darunter der Hilfetext; bei 700 px ist es ausgeblendet.
15. „2 new, refresh to show“ erscheint nach Import neuer Einträge bei aktiver Auswahl; Klick lässt sie einfliegen und entfernt die Zeile.
16. Fortschrittsbalken „Tags 41%“ und „Review 0%“ zeigen die echten Werte.
17. Suchfeld: Verlaufslinie weiss → grün → violett, animiert während einer Suche, steht still bei Motion Off (pulsiert).
18. `⌘K` öffnet die Palette, Treffer erscheinen < 150 ms; `Esc` schliesst und gibt den Fokus zurück.
19. Segment-Button: Klick auf „Clusters“ lässt die weisse Füllung gleiten; `←→` wechselt Formen; `5` zweimal schaltet Spheres → Shells.
20. Eckiger Schalter springt mit Feder; `Space` schaltet; VoiceOver liest „switch, on“.
21. Dropdown: Typeahead springt, `Esc` schliesst ohne Änderung, `Tab` übernimmt nicht.
22. ARRANGEMENT-Slider: Ziehen morpht live ohne Verzögerung; `⇧→` springt 10 %; aria-valuetext korrekt.
23. Section-Header klappt mit Feder ein, Zustand überlebt Neustart; `⌥`-Klick klappt alle.
24. Canvas-Tooltip: Hover-Pfad verbindet Punkt und Kasten, Kasten verdeckt den Punkt nie, erscheint nach 60 ms.
25. Boxed Labels überlappen nie (Pixeltest bei 4 Zoomstufen) und halten ≥ 4 px Abstand.
26. KI-Aktion erzeugt Banner „Your AI is showing …“ mit Undo; Undo stellt die vorige Ansicht exakt wieder her; Hover pausiert die Restzeit.
27. Toasts: max. 3 gestapelt, Fehler-Toast bleibt bis zum Schliessen.
28. Kontextmenü auf Punkt enthält alle Einträge aus §3.20; „Forget…“ öffnet immer ein Modal.
29. Forget von > 100 Einträgen verlangt die Eingabe „forget“.
30. Siegel-Symbol zeigt voll, hohl, offen, wartend, rot, vergessen korrekt mit Wort daneben in Tabellen.
31. Quellen-Chip-Klick öffnet den Beleg im Inspector und lässt den Punkt aufleuchten; Web-Chips sind gestrichelt.
32. Inspector zeigt bei Hub-Notes „Area hub · active · {from} to {to}“, den Hinweistext wörtlich und kursive Belege „You: …“ / „Assistant: …“.
33. Inspector ohne Auswahl (`⌥⌘I`) zeigt „This view“ mit editierbaren Eigenschaften.
34. Legende „BY FOLDER“ unten links mit NOTES · RECORD-Zahlen und „All {n} areas“; Hover hebt im Canvas hervor.
35. Calendar in der lens: Frage „Which days did I think?“ und Antwort mit echten Zahlen; MERGE AND FOLD-Liste mit Checkboxen; „Merge {n}“ erscheint ab zwei gewählten Tagen.
36. SAVED TABLES: „Name this table“ + Save speichert; „Export counts“ ergibt CSV, „Export picture“ PNG/SVG.
37. VIEW-Drawer: APPEARANCE, DATA COLOURS (7 Paletten mit Farbstreifen, gewählte mit Rahmen), FORM, GROUPS, MOTION, DRAWN vorhanden; Änderungen wirken live.
38. Theme-Wechsel auf Ember färbt den Hintergrund `#170A07`, Paper wechselt Partikel auf normale Mischung.
39. Timeline „When you wrote“: Untertitel wörtlich, beide Diagramme, Fussnote „{n} undated entries are not shown.“; Ziehen über ein Diagramm lässt die Einträge im Gehirn leuchten.
40. Table builder: START FROM-Vorlagen setzen Achsen; „Swap across and down“ tauscht; SHOW OR HIDE blendet Werte aus.
41. Jeder Bildschirm aus §5 zeigt seinen wörtlichen Leer-Satz bei leerer Akte (Screenshot-Suite).
42. Jeder Bildschirm zeigt bei simuliertem Backend-Fehler die flackernde Linie und „Retry“, nie ein rotes Popup.
43. Ledger mit 1 Mio. Zeilen scrollt mit 60 fps; Tagestrenner zeigen Blockstatus.
44. Verify ledger nach manipuliertem Eintrag: rote Zeile mit `--danger`-Balken und Satz „Chain broken on …“.
45. Inbox: `J`/`K` und `1`–`4` funktionieren; Entscheidung erzeugt Toast mit Undo.
46. Tutorial Schritte 1–6 laufen auf der Demo-Akte durch, echte Akte bleibt unverändert (Ledger-Länge gleich).
47. Schnellerfassung `⌥⌘K` aus einer anderen App öffnet das Feld; `note …` hängt an die Tagesnotiz an.
48. Menüleisten-Symbol zeigt Record Live gefüllt/hohl; Menü enthält alle Einträge aus §5.35.
49. Motion Off: keine Positionsbewegung im UI, nur Überblendungen (Frame-Analyse).
50. VoiceOver-Durchlauf: alle Bedienelemente haben Namen, Canvas-Punkte werden mit Datum, Space und Siegel angesagt.
51. Proof-PDF enthält alle Felder aus §5.36, QR-Code enthält nur den Fingerprint.
52. Visuelle Regressionstests aller Hauptansichten in den Paletten Default und Lava sind grün.
