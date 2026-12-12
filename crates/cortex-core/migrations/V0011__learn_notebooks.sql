-- spec/15 Schema-Ergänzungen (Learn, Notebooks), adapted to 03 conventions (D-028): STRICT tables,
-- prefixed ULID ids with length checks, times as INTEGER UTC ms (`due_at` etc.), JSON checked, booleans
-- as 0/1. Where 15 overlaps 02/03 ("Lernkarten", "Studio"), 15 wins: the unused `review_cards`,
-- `review_log`, `studio_items` and `quiz_attempts` of V0005 are replaced (they never held data).
-- Additions beyond the draft, each required by a test in 15: `accepted_at` (test 13: no AI card is
-- due before it is accepted), `quote` (test 10: every AI card carries its evidence quote),
-- `prior_json` on reviews (test 14: `U` undoes the last rating), scheduler + metrics on fsrs_params
-- (A3: SM-2 selectable, test 6: before/after metric).

DROP TABLE quiz_attempts;
DROP TABLE review_log;
DROP TABLE review_cards;
DROP TABLE studio_items;

CREATE TABLE decks (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'dck_*' AND length(id) = 30),
  name        TEXT    NOT NULL UNIQUE,                  -- full path, `Uni::Bio::Zellen`
  parent_id   TEXT    NULL REFERENCES decks(id) ON DELETE CASCADE,
  config_json TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(config_json)),  -- steps, limits, day start
  anki_id     INTEGER NULL,                             -- deck id in an imported .apkg (round trip)
  created_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_decks_parent ON decks(parent_id);

CREATE TABLE note_types (
  id             TEXT    PRIMARY KEY CHECK ((id GLOB 'ntp_*' AND length(id) = 30)
                   OR id IN ('basic','basic_reversed','basic_typed','cloze','image_occlusion','definition','lesson')),
  name           TEXT    NOT NULL,
  fields_json    TEXT    NOT NULL CHECK (json_valid(fields_json)),     -- ["Front","Back"]
  templates_json TEXT    NOT NULL CHECK (json_valid(templates_json)),  -- [{name, qfmt, afmt}] Anki syntax
  css            TEXT    NOT NULL DEFAULT '',
  kind           TEXT    NOT NULL DEFAULT 'standard' CHECK (kind IN ('standard','cloze','image_occlusion')),
  anki_id        INTEGER NULL,
  created_at     INTEGER NOT NULL
) STRICT;

CREATE TABLE card_notes (                               -- "Card Note"; not CORTEX notes
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'cnt_*' AND length(id) = 30),
  note_type_id TEXT    NOT NULL REFERENCES note_types(id) ON DELETE RESTRICT,
  deck_id      TEXT    NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  fields_json  TEXT    NOT NULL CHECK (json_valid(fields_json)),
  tags         TEXT    NOT NULL DEFAULT '',             -- space separated, as in Anki
  source_type  TEXT    NULL CHECK (source_type IS NULL OR source_type IN
                 ('note','lesson','highlight','entity','notebook','file','record','conversation')),
  source_id    TEXT    NULL,
  quote        TEXT    NULL,                            -- evidence, verbatim in the source (15 test 10)
  created_by   TEXT    NOT NULL CHECK (created_by IN ('user','ai','import')),
  accepted_at  INTEGER NULL,                            -- AI proposals stay inert until accepted (test 13)
  run_id       TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  anki_guid    TEXT    NULL,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  CHECK (created_by <> 'user' OR accepted_at IS NOT NULL),
  CHECK ((source_type IS NULL) = (source_id IS NULL))
) STRICT;
CREATE INDEX idx_card_notes_deck   ON card_notes(deck_id);
CREATE INDEX idx_card_notes_source ON card_notes(source_type, source_id) WHERE source_id IS NOT NULL;
CREATE INDEX idx_card_notes_open   ON card_notes(created_at) WHERE accepted_at IS NULL;

CREATE TABLE cards (
  id             TEXT    PRIMARY KEY CHECK (id GLOB 'crd_*' AND length(id) = 30),
  card_note_id   TEXT    NOT NULL REFERENCES card_notes(id) ON DELETE CASCADE,
  ord            INTEGER NOT NULL CHECK (ord >= 0),     -- template index, cloze number - 1, mask index
  state          TEXT    NOT NULL DEFAULT 'new' CHECK (state IN ('new','learning','review','relearning')),
  due_at         INTEGER NULL,                          -- UTC ms; review cards fall due at the day start
  step           INTEGER NOT NULL DEFAULT 0,            -- position in the (re)learning steps
  stability      REAL    NULL,
  difficulty     REAL    NULL,
  interval_days  REAL    NOT NULL DEFAULT 0,
  ease           REAL    NULL,                          -- SM-2 only
  reps           INTEGER NOT NULL DEFAULT 0,
  lapses         INTEGER NOT NULL DEFAULT 0,
  last_review_at INTEGER NULL,
  suspended      INTEGER NOT NULL DEFAULT 0 CHECK (suspended IN (0,1)),
  buried_until   INTEGER NULL,
  flagged        INTEGER NOT NULL DEFAULT 0 CHECK (flagged BETWEEN 0 AND 7),  -- Anki flag colours
  leech          INTEGER NOT NULL DEFAULT 0 CHECK (leech IN (0,1)),
  UNIQUE (card_note_id, ord)
) STRICT;
CREATE INDEX idx_cards_due ON cards(state, due_at) WHERE suspended = 0;

CREATE TABLE reviews (
  id             TEXT    PRIMARY KEY CHECK (id GLOB 'rev_*' AND length(id) = 30),
  card_id        TEXT    NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  rating         INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 4),  -- Again, Hard, Good, Easy
  reviewed_at    INTEGER NOT NULL,
  elapsed_days   REAL    NULL,
  scheduled_days REAL    NULL,
  duration_ms    INTEGER NULL,
  state_before   TEXT    NOT NULL CHECK (state_before IN ('new','learning','review','relearning')),
  prior_json     TEXT    NULL CHECK (prior_json IS NULL OR json_valid(prior_json)),  -- card before, for undo
  kind           TEXT    NOT NULL DEFAULT 'scheduled' CHECK (kind IN ('scheduled','cram','import'))
) STRICT;
CREATE INDEX idx_reviews_card ON reviews(card_id, reviewed_at);
CREATE INDEX idx_reviews_at   ON reviews(reviewed_at);

CREATE TABLE fsrs_params (
  deck_id           TEXT    PRIMARY KEY REFERENCES decks(id) ON DELETE CASCADE,
  scheduler         TEXT    NOT NULL DEFAULT 'fsrs' CHECK (scheduler IN ('fsrs','sm2')),
  params_json       TEXT    NOT NULL CHECK (json_valid(params_json)),
  desired_retention REAL    NOT NULL DEFAULT 0.9 CHECK (desired_retention BETWEEN 0.7 AND 0.97),
  optimized_at      INTEGER NULL,
  review_count      INTEGER NOT NULL DEFAULT 0,
  metric_before     REAL    NULL,                     -- log loss / RMSE before and after optimising (test 6)
  metric_after      REAL    NULL
) STRICT;

CREATE TABLE notebooks (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'nbk_*' AND length(id) = 30),
  title       TEXT    NOT NULL,
  description TEXT    NULL,
  temporary   INTEGER NOT NULL DEFAULT 0 CHECK (temporary IN (0,1)),  -- an ad-hoc selection (former Studio)
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
) STRICT;

CREATE TABLE notebook_sources (
  notebook_id TEXT    NOT NULL REFERENCES notebooks(id) ON DELETE CASCADE,
  source_type TEXT    NOT NULL CHECK (source_type IN ('note','conversation','folder','file','web','audio','record')),
  source_id   TEXT    NOT NULL,                       -- a view on the record: nothing is stored twice
  added_at    INTEGER NOT NULL,
  enabled     INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  PRIMARY KEY (notebook_id, source_type, source_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE notebook_outputs (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'nbo_*' AND length(id) = 30),
  notebook_id TEXT    NOT NULL REFERENCES notebooks(id) ON DELETE CASCADE,
  kind        TEXT    NOT NULL CHECK (kind IN ('audio','slides','mindmap','quiz','guide','faq','timeline','briefing','compare','gaps')),
  content_ref TEXT    NOT NULL,                       -- att_… (audio, slides) or note_… (guide, faq, …)
  options_json TEXT   NOT NULL DEFAULT '{}' CHECK (json_valid(options_json)),
  model       TEXT    NULL,
  run_id      TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_notebook_outputs ON notebook_outputs(notebook_id, kind);

CREATE TABLE quiz_attempts (                          -- re-created on notebook outputs (was on studio_items)
  id                TEXT    PRIMARY KEY CHECK (id GLOB 'qza_*' AND length(id) = 30),
  notebook_output_id TEXT   NOT NULL REFERENCES notebook_outputs(id) ON DELETE CASCADE,
  answers           TEXT    NOT NULL CHECK (json_valid(answers)),
  score             INTEGER NOT NULL,
  total             INTEGER NOT NULL CHECK (total >= score AND score >= 0),
  created_at        INTEGER NOT NULL
) STRICT;

-- standard note types (15 A2), Anki template syntax; created_at = 0 marks built-ins
INSERT INTO note_types(id, name, fields_json, templates_json, css, kind, created_at) VALUES
 ('basic', 'Basic', '["Front","Back"]',
  '[{"name":"Card 1","qfmt":"{{Front}}","afmt":"{{FrontSide}}<hr id=answer>{{Back}}"}]', '', 'standard', 0),
 ('basic_reversed', 'Basic (and reversed card)', '["Front","Back"]',
  '[{"name":"Card 1","qfmt":"{{Front}}","afmt":"{{FrontSide}}<hr id=answer>{{Back}}"},{"name":"Card 2","qfmt":"{{Back}}","afmt":"{{FrontSide}}<hr id=answer>{{Front}}"}]', '', 'standard', 0),
 ('basic_typed', 'Basic (type in the answer)', '["Front","Back"]',
  '[{"name":"Card 1","qfmt":"{{Front}}\n\n{{type:Back}}","afmt":"{{Front}}<hr id=answer>{{type:Back}}"}]', '', 'standard', 0),
 ('cloze', 'Cloze', '["Text","Back Extra"]',
  '[{"name":"Cloze","qfmt":"{{cloze:Text}}","afmt":"{{cloze:Text}}<br>{{Back Extra}}"}]', '', 'cloze', 0),
 ('image_occlusion', 'Image Occlusion', '["Occlusion","Image","Header","Back Extra","Comments"]',
  '[{"name":"Image Occlusion","qfmt":"{{#Header}}<div>{{Header}}</div>{{/Header}}{{cloze:Occlusion}}","afmt":"{{#Header}}<div>{{Header}}</div>{{/Header}}{{cloze:Occlusion}}<br>{{Back Extra}}"}]', '', 'image_occlusion', 0),
 ('definition', 'Definition', '["Term","Definition","Source"]',
  '[{"name":"Term → Definition","qfmt":"{{Term}}","afmt":"{{FrontSide}}<hr id=answer>{{Definition}}"},{"name":"Definition → Term","qfmt":"{{Definition}}","afmt":"{{FrontSide}}<hr id=answer>{{Term}}"}]', '', 'standard', 0),
 ('lesson', 'Lesson', '["Situation","Rule","Why"]',
  '[{"name":"Situation → Rule","qfmt":"{{Situation}}","afmt":"{{FrontSide}}<hr id=answer>{{Rule}}{{#Why}}<br><small>{{Why}}</small>{{/Why}}"}]', '', 'standard', 0);
