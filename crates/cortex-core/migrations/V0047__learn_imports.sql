-- Learn imports (spec/15 A7): one row per `.apkg` / `.colpkg` / CSV import, with the counts the
-- import screen and 15 test 1 compare (cards, notes, reviews, media), so an import can be shown,
-- checked and undone (`DELETE FROM card_notes WHERE import_id = …` cascades to cards and reviews).
CREATE TABLE learn_imports (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'lim_*' AND length(id) = 30),
  kind        TEXT    NOT NULL CHECK (kind IN ('apkg','colpkg','csv')),
  file_name   TEXT    NOT NULL,
  counts_json TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(counts_json)),
  created_at  INTEGER NOT NULL
) STRICT;
ALTER TABLE card_notes ADD COLUMN import_id TEXT NULL REFERENCES learn_imports(id) ON DELETE CASCADE;
CREATE INDEX idx_card_notes_import ON card_notes(import_id) WHERE import_id IS NOT NULL;
-- AnkiConnect (15 A7) speaks in integer note ids; imported notes keep Anki's, others get one when
-- first named through the local API.
ALTER TABLE card_notes ADD COLUMN anki_id INTEGER NULL;
CREATE UNIQUE INDEX idx_card_notes_anki_id ON card_notes(anki_id) WHERE anki_id IS NOT NULL;
CREATE UNIQUE INDEX idx_cards_anki_id ON cards(anki_id) WHERE anki_id IS NOT NULL;
