# 19 – Range: Denken über viele Gebiete sichtbar machen

> Nachtrag nach einer weiteren Referenz (ein Clip, der Sätze wie „focus on your studies“, „you can only work in one field“, „a jack of all trades is good at none“ mit „polymaths:“ beantwortet und dazu zeigt, wie ein Mensch quer durch viele Gebiete denkt – in rot-lachsfarbener Palette mit Treemap, zusammenlaufenden Linienbündeln, Gebiet-×-Zeit-Matrix, Baum aus Kästchen und gefüllten Blasen-Clustern). Daraus wird eine Funktion: **Range** zeigt die Breite des eigenen Denkens und vor allem die **Brücken zwischen Gebieten** – dort entstehen oft die besten Ideen. Gehört in Phase 5 (Ansichten) und Phase 6 (Brücken-Kennzahlen, Promo-Stil). Verweise: Brücken-Algorithmus `05_gedaechtnis_recall.md`, Formen/Animation `09_visualisierung_animation.md`, Design `08_design_bildschirme.md`, Promo `18_promo_videos.md`.

## 1. Begriffe

- **Field (Gebiet):** grobe Wissensdomäne eines Eintrags (z. B. Medicine, Finance, Software, Design, Music, Law, Physics, Writing, Sport …). Automatisch klassifiziert (Taxonomie mit ~40 Gebieten, erweiterbar), unabhängig von Spaces/Ordnern; ein Eintrag kann 1–3 Gebiete haben (mit Gewicht).
- **Range:** Anzahl Gebiete mit nennenswerter Aktivität (≥ 1 % der Einträge eines Zeitraums) plus Verteilung (Shannon-Entropie, normiert 0–1).
- **Bridge (Brücke):** eine Note, Direction oder ein Gespräch, das zwei oder mehr Gebiete verbindet (Belege aus beiden Gebieten), z. B. eine Finanz-Idee, die aus einer Physik-Notiz kommt.
- **Transfer:** eine Idee, die zuerst in Gebiet A auftaucht und später in Gebiet B angewendet wird (gleicher Kern, Embedding-Ähnlichkeit > 0,8, zeitlich versetzt).

## 2. Ansichten (neue ANSWERS)

| Ansicht | Frage | Darstellung |
|---|---|---|
| **Range** | In wie vielen Gebieten denke ich? | Treemap: verschachtelte Rechtecke (Gebiet → Projekt → Note), jedes Rechteck gefüllt mit Partikeln seiner Einträge, Kanten 1 px, Boxed Labels; Klick zoomt hinein. Klartext: „You think across 14 fields. The widest month was March 2026.“ |
| **Bridges** | Wo verbinde ich Gebiete? | Linienbündel: jedes Gebiet ist ein Startpunkt links, Linien laufen zu den Brücken-Notes rechts zusammen (Edge-Bundling), Farbe je Gebiet, dichte Bündel leuchten; Hover zeigt die Brücke mit Belegen aus beiden Gebieten. |
| **Fields × Time** | Wann war ich wo? | Matrix: Zeilen = Gebiete (beschriftet links), Spalten = Wochen/Monate, Zellen = Partikel-Dichte; Brücken als kleine helle Marker, die Zeilen verbinden. |
| **Transfers** | Was habe ich von einem Gebiet ins andere getragen? | Bögen von Gebiet A (früh) zu Gebiet B (spät) über einer Zeitachse, mit Zeitabstand („carried from Physics to Finance after 14 months“). |
| **Lineage** | Woher kommt diese Idee? | Baum aus Kästchen (Notes/Einträge) mit gebogenen Verbindungen, die eine Idee über ihre Vorläufer in verschiedenen Gebieten zurückverfolgt; die gewählte Idee leuchtet, rechte Spalte zeigt die Note. |

Alle Ansichten drehbar wie in `16_3d_drehen_hyperreal.md` (Treemap und Matrix als Ebene im Raum mit Tiefe).

## 3. Kennzahlen (im Today-Screen und in Pulse)

- `RANGE` – Anzahl aktiver Gebiete (30 Tage / 12 Monate) und normierte Entropie.
- `BRIDGES` – neue Brücken diesen Monat, mit Link zur stärksten.
- `TRANSFERS` – erkannte Übertragungen mit mittlerem Zeitabstand.
- Ehrlich: keine Bewertung „gut/schlecht“; Breite wird gezeigt, nicht benotet.

## 4. Für die KI

- MCP-Tool `bridges(topic?)` → Brücken mit Belegen; `range(period)` → Gebiete und Verteilung.
- Recall nutzt Brücken: Bei einer Frage in Gebiet B werden relevante Einträge aus anderen Gebieten mit hoher Ähnlichkeit als „from another field“ markiert mitgeliefert (max. 2 im Budget), damit Modelle auf Querverbindungen kommen.
- Council (`13`) kann „cross-field“ als Prüfkriterium nutzen: Gibt es in der Akte eine Lösung aus einem anderen Gebiet?

## 5. Look

- Bevorzugte Palette dieser Ansichten in der Referenz: **Sunset/Lava** (Rot, Lachs, Pfirsich, Creme auf Schwarz); funktionieren mit allen Paletten.
- Gefüllte Blasen-Variante von Clusters (siehe Bubbles in `09`) mit Gebiet als Farbe ist die Standardform für „Range“ im Gehirn-Kontext.

## 6. Promo-Stil I „Polymath“ (ergänzt `18_promo_videos.md`)

Aufbau: drei Gegenstimmen als grosse weisse Text-Karten in Anführungszeichen (eigene Formulierungen, z. B. „stick to one thing“, „you can't be good at everything“, „pick a lane“), dazwischen harte Schnitte auf Range-Treemap, Fields × Time, Bridges-Bündel, Lineage-Baum, Bubbles, Node-Gehirn in Sunset-Palette; dann ein einzelnes Wort in Palettenfarbe („range:“ oder „polymaths:“) über dem Bridges-Bündel; Ende: „cortex shows where your fields meet.“ 15–20 s.

## Schema-Ergänzungen

```sql
CREATE TABLE fields (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, parent_id INTEGER REFERENCES fields(id), custom INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE record_fields (
  record_id TEXT NOT NULL, field_id INTEGER NOT NULL REFERENCES fields(id), weight REAL NOT NULL CHECK (weight > 0 AND weight <= 1),
  run_id TEXT, PRIMARY KEY (record_id, field_id)
);
CREATE INDEX record_fields_field ON record_fields(field_id);
CREATE TABLE bridges (
  id TEXT PRIMARY KEY, object_type TEXT NOT NULL, object_id TEXT NOT NULL,
  fields_json TEXT NOT NULL, strength REAL NOT NULL, first_at TEXT NOT NULL, created_at TEXT NOT NULL
);
CREATE TABLE transfers (
  id TEXT PRIMARY KEY, from_field INTEGER NOT NULL REFERENCES fields(id), to_field INTEGER NOT NULL REFERENCES fields(id),
  from_seq INTEGER NOT NULL, to_seq INTEGER NOT NULL, similarity REAL NOT NULL, gap_days INTEGER NOT NULL, created_at TEXT NOT NULL
);
```
(Falls `05_gedaechtnis_recall.md` bereits eine Tabelle `bridges` definiert, diese erweitern statt doppelt anlegen.)

## Tests & Abnahme

1. Demo-Akte mit 12 Gebieten → Range zeigt 12, Entropie stimmt mit Referenzrechnung.
2. Treemap-Flächen proportional zur Anzahl Einträge (Abweichung < 1 %).
3. Brücke wird nur erkannt, wenn Belege aus ≥ 2 Gebieten vorliegen.
4. Transfer: gleiche Idee in Gebiet A (Jan) und B (Mai) → Transfer mit 4 Monaten Abstand.
5. Bridges-Hover zeigt Belege aus beiden Gebieten wörtlich.
6. Fields × Time stimmt mit SQL-Referenzabfrage überein.
7. Lineage-Baum verfolgt eine Demo-Idee über 3 Vorläufer zurück.
8. Recall liefert bei einer Frage in Gebiet B max. 2 markierte Einträge aus anderen Gebieten.
9. Alle neuen Ansichten 60 fps auf M1, drehbar, Motion Off ohne Animation.
10. Promo-Vorlage I rendert in 9:16 und 16:9 und besteht `cortex promo check`.
