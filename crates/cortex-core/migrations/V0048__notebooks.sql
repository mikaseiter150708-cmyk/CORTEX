-- Notebooks (spec 15 Part B) on top of V0011 (D-060).
-- 1. `notebook_sources` takes lessons as a source ("the notebook knows the own Lessons", 15 B3); SQLite
--    cannot change a CHECK, so the table is rebuilt (it holds only pointers, never text).
-- 2. `notebook_outputs` keeps a generated output itself (02 §0.2 rule 1: studio outputs are their own
--    artefacts): `body_json` holds it and `content_ref` is `inline` until it is saved as a note
--    (`note_…`) or rendered to a file (`att_…`); `title` is what the list shows.

CREATE TABLE notebook_sources_v48 (
  notebook_id TEXT    NOT NULL REFERENCES notebooks(id) ON DELETE CASCADE,
  source_type TEXT    NOT NULL CHECK (source_type IN
                ('note','conversation','folder','file','web','audio','record','lesson')),
  source_id   TEXT    NOT NULL,                       -- a view on the record: nothing is stored twice
  added_at    INTEGER NOT NULL,
  enabled     INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  PRIMARY KEY (notebook_id, source_type, source_id)
) STRICT, WITHOUT ROWID;
INSERT INTO notebook_sources_v48(notebook_id, source_type, source_id, added_at, enabled)
  SELECT notebook_id, source_type, source_id, added_at, enabled FROM notebook_sources;
DROP TABLE notebook_sources;
ALTER TABLE notebook_sources_v48 RENAME TO notebook_sources;
CREATE INDEX idx_notebook_sources_source ON notebook_sources(source_type, source_id);

ALTER TABLE notebook_outputs ADD COLUMN title TEXT NULL;
ALTER TABLE notebook_outputs ADD COLUMN body_json TEXT NULL
  CHECK (body_json IS NULL OR json_valid(body_json));
CREATE INDEX idx_notebooks_updated ON notebooks(updated_at DESC);
