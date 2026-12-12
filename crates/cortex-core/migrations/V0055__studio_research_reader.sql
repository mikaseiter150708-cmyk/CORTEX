-- Phase 8 (02 §2, §6–§8; D-078): Studio over a selection, Research (record + web, separate sources),
-- Reader with highlights and the Daily Review that ends in Learn.
--
-- 1. `studio_outputs` (02's name; 03's `studio_items` was dropped by V0011 when Notebooks took the
--    overlapping formats): one generated output over a resolved selection. Generated outputs are their
--    own artefacts (02 §0.2 rule 1); the selection is kept with the hash of its resolved refs (§2.1) so
--    a result shows what it came from, and a new run over the same selection is a new version.
CREATE TABLE studio_outputs (
  id                 TEXT    PRIMARY KEY CHECK (id GLOB 'std_*' AND length(id) = 30),
  format             TEXT    NOT NULL CHECK (format IN
                       ('report','outline','audio','mindmap','cards','quiz','timeline')),
  title              TEXT    NOT NULL,
  selection_json     TEXT    NOT NULL CHECK (json_valid(selection_json)),
  selection_hash     TEXT    NOT NULL CHECK (length(selection_hash) = 64),   -- hex SHA-256 of the refs
  refs_count         INTEGER NOT NULL CHECK (refs_count >= 0),
  options_json       TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(options_json)),
  body_json          TEXT    NOT NULL CHECK (json_valid(body_json)),
  mode               TEXT    NOT NULL CHECK (mode IN ('extractive','generative')),
  model              TEXT    NULL,
  dropped_statements INTEGER NOT NULL DEFAULT 0 CHECK (dropped_statements >= 0),
  version            INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
  notebook_id        TEXT    NULL REFERENCES notebooks(id) ON DELETE SET NULL,  -- "Open in Notebooks"
  record_id          TEXT    NULL REFERENCES records(id) ON DELETE SET NULL,    -- "Attach proof"
  file_path          TEXT    NULL,                                              -- audio, relative to the home
  created_by         TEXT    NOT NULL CHECK (created_by IN ('human','machine')),
  created_at         INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_studio_outputs_sel ON studio_outputs(selection_hash, format, version);
CREATE INDEX idx_studio_outputs_created ON studio_outputs(created_at DESC);

-- 2. Research: whether the web part ran and through which provider; the cached page text (encrypted
--    with the record) lives 30 days unless the page was taken into the Reader (02 §7.3 rule 3).
ALTER TABLE research_runs ADD COLUMN web INTEGER NOT NULL DEFAULT 0 CHECK (web IN (0,1));
ALTER TABLE research_runs ADD COLUMN provider TEXT NULL;
ALTER TABLE research_runs ADD COLUMN created_by TEXT NOT NULL DEFAULT 'human'
  CHECK (created_by IN ('human','machine'));
ALTER TABLE research_web_sources ADD COLUMN text TEXT NULL;
ALTER TABLE research_web_sources ADD COLUMN expires_at INTEGER NULL;
ALTER TABLE research_web_sources ADD COLUMN reader_item_id TEXT NULL;
CREATE INDEX idx_research_runs_created ON research_runs(created_at DESC);
CREATE INDEX idx_research_cache_expiry ON research_web_sources(expires_at) WHERE text IS NOT NULL;

-- 3. Reader: the cleaned original (inside the encrypted database), the last read paragraph, and a
--    title/site cache for the library list; highlights get the Daily Review's strength (02 §8.4) and
--    the card they became.
ALTER TABLE reader_items ADD COLUMN title TEXT NULL;
ALTER TABLE reader_items ADD COLUMN snapshot_html TEXT NULL;
ALTER TABLE reader_items ADD COLUMN position INTEGER NOT NULL DEFAULT 0 CHECK (position >= 0);
CREATE INDEX idx_reader_items_saved ON reader_items(saved_at DESC);
ALTER TABLE highlights ADD COLUMN strength REAL NOT NULL DEFAULT 1 CHECK (strength BETWEEN 0.25 AND 4);
ALTER TABLE highlights ADD COLUMN shown_count INTEGER NOT NULL DEFAULT 0 CHECK (shown_count >= 0);
ALTER TABLE highlights ADD COLUMN card_note_id TEXT NULL REFERENCES card_notes(id) ON DELETE SET NULL;

-- 4. Cards follow their source (02 test 23): a card made from an entry or a highlight is deleted when
--    the entry is forgotten (the record row goes, a highlight with it), and marked for review when the
--    entry is amended (the old version stops being current). The mark is an Anki tag, so it shows in
--    Browse and travels in an .apkg export.
CREATE TRIGGER trg_card_notes_record_gone AFTER DELETE ON records
BEGIN
  DELETE FROM card_notes WHERE source_type = 'record' AND source_id = OLD.id;
END;
CREATE TRIGGER trg_card_notes_highlight_gone AFTER DELETE ON highlights
BEGIN
  DELETE FROM card_notes WHERE source_type = 'highlight' AND source_id = OLD.id;
END;
CREATE TRIGGER trg_card_notes_record_amended AFTER UPDATE OF is_current ON records
WHEN OLD.is_current = 1 AND NEW.is_current = 0
BEGIN
  UPDATE card_notes SET tags = trim(tags || ' cortex::needs_review')
   WHERE source_type = 'record' AND source_id = OLD.id
     AND (' ' || tags || ' ') NOT LIKE '% cortex::needs_review %';
  UPDATE card_notes SET tags = trim(tags || ' cortex::needs_review')
   WHERE source_type = 'highlight'
     AND source_id IN (SELECT id FROM highlights WHERE json_extract(anchor_json, '$.record') = OLD.id)
     AND (' ' || tags || ' ') NOT LIKE '% cortex::needs_review %';
END;
