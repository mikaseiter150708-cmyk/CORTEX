-- Learn (spec/15 A3–A4), phase 8: what V0011 left open for the review screen and for cards made
-- from the record.
-- * `card_notes.rejected_at`: a discarded proposal stays as a tombstone so the same evidence is not
--   proposed again; `duplicate_of` + `similarity`: a proposal that is a near-duplicate (> 0.92) of an
--   existing card note is offered as a merge instead of a new card (15 test 12); `quality_json`: the
--   checks a proposal passed and what was shortened (15 test 11).
-- * `cards.comment`: the person's note on a card (A3 "Notiz zur Karte").
-- * `cards.anki_id`: the card id of an imported `.apkg` (round trip, revlog mapping).
ALTER TABLE card_notes ADD COLUMN rejected_at INTEGER NULL;
ALTER TABLE card_notes ADD COLUMN duplicate_of TEXT NULL REFERENCES card_notes(id) ON DELETE SET NULL;
ALTER TABLE card_notes ADD COLUMN similarity REAL NULL CHECK (similarity IS NULL OR similarity BETWEEN -1 AND 1);
ALTER TABLE card_notes ADD COLUMN quality_json TEXT NULL CHECK (quality_json IS NULL OR json_valid(quality_json));
ALTER TABLE cards ADD COLUMN comment TEXT NULL;
ALTER TABLE cards ADD COLUMN anki_id INTEGER NULL;
CREATE INDEX idx_card_notes_guid ON card_notes(anki_guid) WHERE anki_guid IS NOT NULL;
CREATE INDEX idx_cards_buried ON cards(buried_until) WHERE buried_until IS NOT NULL;
CREATE INDEX idx_reviews_kind_at ON reviews(kind, reviewed_at);
