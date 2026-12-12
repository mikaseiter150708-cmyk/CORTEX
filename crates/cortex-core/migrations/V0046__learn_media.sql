-- Learn media (spec/15 A5, A7): images and sounds of cards, by the file name the card's HTML uses
-- (`<img src="cell.png">`, `[sound:word.mp3]`), as Anki keeps them. Kept inside the encrypted
-- database (they are part of the record and small); the bytes are read one file at a time.
CREATE TABLE card_media (
  name       TEXT    PRIMARY KEY CHECK (length(name) BETWEEN 1 AND 255 AND name NOT GLOB '*/*'),
  sha256     BLOB    NOT NULL CHECK (length(sha256) = 32),
  mime       TEXT    NOT NULL,
  size       INTEGER NOT NULL CHECK (size >= 0),
  data       BLOB    NOT NULL,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_card_media_sha ON card_media(sha256);
