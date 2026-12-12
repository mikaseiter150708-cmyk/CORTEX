-- Outliner mode and addressable blocks (spec 02 §5, D-077) on top of `note_blocks` of V0005 (not
-- `blocks`: those are the daily seals of the ledger, D-017).
-- 1. `notes.edit_mode`: a note is edited as `document` (running text) or `outline` (blocks); the
--    Markdown file stays valid Markdown in both (an outline is a nested `- ` list).
-- 2. `note_blocks.text`: the words of a block that no record holds yet, i.e. a block taken over from
--    the note's own sealed text when the note was switched to outline mode. The first time the block
--    is written it becomes a record (02 §5.2 rule 2) and `text` goes back to NULL: the text then lives
--    in `records` only (02 §0.2 rule 1).
-- 3. `note_blocks.created_at` / `updated_at`, and `note_blocks.version_no` of the record version on
--    view. `last_seq` (V0005) is the seal of the current version.
-- 4. `note_block_refs`: which block refers to (`((blk_…))`) or embeds (`!((blk_…))`) which block, as
--    the text of its current version says. Structure, never text.
-- 5. Source kind `cortex_outline`: a written block is sealed live under it.

ALTER TABLE notes ADD COLUMN edit_mode TEXT NOT NULL DEFAULT 'document' CHECK (edit_mode IN ('document','outline'));
ALTER TABLE note_blocks ADD COLUMN text TEXT NULL;
ALTER TABLE note_blocks ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE note_blocks ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE note_blocks ADD COLUMN version_no INTEGER NOT NULL DEFAULT 0;
CREATE INDEX idx_note_blocks_record ON note_blocks(record_id) WHERE record_id IS NOT NULL;

CREATE TABLE note_block_refs (
  from_block TEXT    NOT NULL REFERENCES note_blocks(id) ON DELETE CASCADE,
  to_block   TEXT    NOT NULL,                       -- may name a block that is gone (shown as missing)
  embed      INTEGER NOT NULL DEFAULT 0 CHECK (embed IN (0,1)),
  PRIMARY KEY (from_block, to_block, embed)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_block_refs_to ON note_block_refs(to_block);

INSERT OR IGNORE INTO source_kinds(kind, family, live, label, builtin) VALUES
  ('cortex_outline', 'capture', 1, 'Outline', 1);
