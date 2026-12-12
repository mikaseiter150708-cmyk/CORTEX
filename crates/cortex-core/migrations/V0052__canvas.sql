-- Canvas board (spec 02 §3, D-077) on top of the index tables of V0005 (`canvases`, `canvas_cards`).
-- The `.canvas` file in the vault is the truth for positions; these rows are the index.
-- 1. `canvases.file_hash`: SHA-256 of the file as CORTEX last wrote or read it. A file on disk with
--    another hash was changed outside (Obsidian); a save over it keeps the other version as
--    `<slug>.conflict-<date>.canvas` and reports it in the Inbox (02 §3.4).
-- 2. `canvas_cards.created_by` / `fill_id`: cards laid out by "Fill from question" carry
--    `created_by = 'ai'` and the fill they came from, so `Undo` removes exactly them (02 §3.3).
-- 3. `canvas_fills`: one row per fill: the question, the resolved selection and its hash (02 §2.1),
--    what was kept, and when it was undone.
-- 4. Source kind `cortex_canvas`: a text card is its own record (`author = human`), sealed live.

ALTER TABLE canvases ADD COLUMN file_hash BLOB NULL CHECK (file_hash IS NULL OR length(file_hash) = 32);
ALTER TABLE canvases ADD COLUMN cards INTEGER NOT NULL DEFAULT 0;
ALTER TABLE canvas_cards ADD COLUMN created_by TEXT NOT NULL DEFAULT 'user' CHECK (created_by IN ('user','ai'));
ALTER TABLE canvas_cards ADD COLUMN fill_id TEXT NULL;
CREATE INDEX idx_canvas_cards_fill ON canvas_cards(fill_id) WHERE fill_id IS NOT NULL;
CREATE INDEX idx_canvases_updated ON canvases(updated_at DESC);

CREATE TABLE canvas_fills (
  id             TEXT    PRIMARY KEY CHECK (id GLOB 'cfl_*' AND length(id) = 30),
  canvas_id      TEXT    NOT NULL REFERENCES canvases(id) ON DELETE CASCADE,
  question       TEXT    NOT NULL,
  selection_json TEXT    NOT NULL CHECK (json_valid(selection_json)),
  selection_hash BLOB    NOT NULL CHECK (length(selection_hash) = 32),
  proposal_json  TEXT    NOT NULL CHECK (json_valid(proposal_json)),   -- the preview (ghost cards)
  kept           INTEGER NOT NULL DEFAULT 0,
  status         TEXT    NOT NULL DEFAULT 'preview' CHECK (status IN ('preview','kept','discarded','undone')),
  created_by     TEXT    NOT NULL CHECK (created_by IN ('user','ai')),
  created_at     INTEGER NOT NULL,
  decided_at     INTEGER NULL
) STRICT;
CREATE INDEX idx_canvas_fills_canvas ON canvas_fills(canvas_id, created_at DESC);

INSERT OR IGNORE INTO source_kinds(kind, family, live, label, builtin) VALUES
  ('cortex_canvas', 'capture', 1, 'Canvas board', 1);
