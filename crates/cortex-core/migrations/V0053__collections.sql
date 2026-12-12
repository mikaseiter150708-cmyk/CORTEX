-- Collections & types (spec 02 §4, D-077).
-- 1. `entity_type_fields` is rebuilt: SQLite cannot change a CHECK, and 02 §4.2 has the field types
--    `checkbox`, `file` and `rollup` (03 had `bool`, which becomes `checkbox`), plus `required` and
--    `sensitive` (02 Schema-Ergänzungen; `sensitive` = never to an AI, the 03 option `never_to_ai`).
-- 2. `entity_field_values` is rebuilt bi-temporal (02 §4.1, §4.4 rule 4): one row per value with
--    `source` (`user`/`ai`/`import`), `status` (`suggested`/`accepted`/`rejected`), `valid_from` /
--    `valid_to` (world time) and `recorded_at` / `closed_at` (knowledge time). A value the person sets
--    is sealed as a record (`record_id`, 02 §0.2 rule 2); evidence of an AI value is in `provenance`
--    (`object_type = 'entity_field'`). The old one-row-per-field values are carried over as accepted.
--    Order matters with foreign keys on: the values go first, so dropping the old field table
--    cascades into nothing.
-- 3. The twelve standard types of 02 §4.3 with their fields (fixed ids). Built-in fields of 03 that
--    §4.3 renames are renamed in place; those §4.3 does not have are removed when no value uses them.
-- 4. `entity_types` gets `mark` (one mono letter, no emoji), `color` (a slot of the palette, so every
--    theme draws it in its own colours), `template_json` (the template of a type: default values and a
--    body for its notes) and `standard` (one of the twelve).
-- 5. Source kind `cortex_collections`: a value the person sets is sealed live under it.

CREATE TABLE efv_v53_old AS SELECT * FROM entity_field_values;
DROP TABLE entity_field_values;

CREATE TABLE etf_v53 (
  id         TEXT    PRIMARY KEY CHECK (id GLOB 'fdef_*' AND length(id) = 31),
  type_key   TEXT    NOT NULL REFERENCES entity_types(key) ON DELETE CASCADE,
  field_key  TEXT    NOT NULL CHECK (field_key GLOB '[a-z]*' AND field_key NOT GLOB '*[^a-z0-9_]*'),
  label      TEXT    NOT NULL,
  data_type  TEXT    NOT NULL CHECK (data_type IN ('text','number','date','datetime','select','multi_select',
                                                     'entity_ref','url','checkbox','rating','duration','file','rollup')),
  options    TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(options)),
  storage    TEXT    NOT NULL DEFAULT 'eav' CHECK (storage IN ('eav','computed') OR storage GLOB 'column:*'),
  sort       INTEGER NOT NULL DEFAULT 0,
  required   INTEGER NOT NULL DEFAULT 0 CHECK (required IN (0,1)),
  sensitive  INTEGER NOT NULL DEFAULT 0 CHECK (sensitive IN (0,1)),
  ai_fill    INTEGER NOT NULL DEFAULT 1 CHECK (ai_fill IN (0,1)),
  created_by TEXT    NOT NULL,
  UNIQUE (type_key, field_key),
  CHECK ((data_type = 'rollup') = (storage = 'computed'))
) STRICT;
INSERT INTO etf_v53(id, type_key, field_key, label, data_type, options, storage, sort, required, sensitive, ai_fill, created_by)
  SELECT id, type_key, field_key, label,
         CASE data_type WHEN 'bool' THEN 'checkbox' ELSE data_type END,
         options, storage, sort, 0,
         CASE WHEN json_extract(options, '$.never_to_ai') THEN 1 ELSE 0 END,
         ai_fill, created_by
    FROM entity_type_fields;
DROP TABLE entity_type_fields;
ALTER TABLE etf_v53 RENAME TO entity_type_fields;
CREATE INDEX idx_etf_type ON entity_type_fields(type_key, sort);

CREATE TABLE entity_field_values (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'fval_*' AND length(id) = 31),
  entity_id   TEXT    NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
  field_id    TEXT    NOT NULL REFERENCES entity_type_fields(id) ON DELETE CASCADE,
  value_json  TEXT    NOT NULL CHECK (json_valid(value_json)),
  source      TEXT    NOT NULL CHECK (source IN ('user','ai','import')),
  confidence  REAL    NULL CHECK (confidence IS NULL OR confidence BETWEEN 0 AND 1),
  status      TEXT    NOT NULL CHECK (status IN ('suggested','accepted','rejected')),
  valid_from  INTEGER NULL,                   -- world time the value holds from (NULL = unknown)
  valid_to    INTEGER NULL,                   -- world time it stopped holding (NULL = holds now)
  recorded_at INTEGER NOT NULL,               -- knowledge time: when CORTEX learned it
  closed_at   INTEGER NULL,                   -- knowledge time: when a newer value replaced it
  record_id   TEXT    NULL REFERENCES records(id) ON DELETE SET NULL,   -- the sealed entry of a person's value
  inbox_id    TEXT    NULL,                   -- the Inbox item of a suggestion between 0.6 and 0.8
  CHECK (valid_to IS NULL OR valid_from IS NULL OR valid_to >= valid_from),
  CHECK (status <> 'suggested' OR source = 'ai')
) STRICT;
CREATE INDEX idx_efv_entity ON entity_field_values(entity_id, field_id, recorded_at);
CREATE INDEX idx_efv_field ON entity_field_values(field_id, status);
CREATE UNIQUE INDEX idx_efv_current ON entity_field_values(entity_id, field_id)
  WHERE status = 'accepted' AND valid_to IS NULL AND closed_at IS NULL;
INSERT INTO entity_field_values(id, entity_id, field_id, value_json, source, confidence, status, recorded_at)
  SELECT 'fval_' || substr(upper(hex(randomblob(13))), 1, 26), entity_id, field_id, value_json, set_by, confidence,
         'accepted', updated_at
    FROM efv_v53_old;
DROP TABLE efv_v53_old;

ALTER TABLE entity_types ADD COLUMN mark TEXT NULL CHECK (mark IS NULL OR length(mark) = 1);
ALTER TABLE entity_types ADD COLUMN color TEXT NULL;
ALTER TABLE entity_types ADD COLUMN template_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(template_json));
ALTER TABLE entity_types ADD COLUMN standard INTEGER NOT NULL DEFAULT 0 CHECK (standard IN (0,1));

-- the twelve standard types of 02 §4.3 (place, tool and concept exist since V0002)
UPDATE entity_types SET standard = 1, mark = CASE key
    WHEN 'person' THEN 'P' WHEN 'project' THEN 'J' WHEN 'book' THEN 'B' WHEN 'film' THEN 'F'
    WHEN 'company' THEN 'C' WHEN 'meeting' THEN 'M' WHEN 'idea' THEN 'I' WHEN 'task' THEN 'T'
    WHEN 'article' THEN 'A' WHEN 'place' THEN 'L' WHEN 'tool' THEN 'O' WHEN 'concept' THEN 'K' END,
  color = CASE key
    WHEN 'person' THEN 'palette:0' WHEN 'project' THEN 'palette:1' WHEN 'book' THEN 'palette:2'
    WHEN 'film' THEN 'palette:3' WHEN 'company' THEN 'palette:4' WHEN 'meeting' THEN 'palette:5'
    WHEN 'idea' THEN 'palette:6' WHEN 'task' THEN 'palette:7' WHEN 'article' THEN 'palette:8'
    WHEN 'place' THEN 'palette:9' WHEN 'tool' THEN 'palette:10' WHEN 'concept' THEN 'palette:11' END
  WHERE key IN ('person','project','book','film','company','meeting','idea','task','article','place','tool','concept');

-- built-in fields of 03 that 02 §4.3 names otherwise
UPDATE entity_type_fields SET field_key = 'organization', label = 'Organization' WHERE id = 'fdef_00000000000000000000000006';
UPDATE entity_type_fields SET options = '{"choices":["want","reading","read","abandoned"]}', sort = 1 WHERE id = 'fdef_00000000000000000000000003';
UPDATE entity_type_fields SET sensitive = 1, ai_fill = 0, sort = 5 WHERE id = 'fdef_00000000000000000000000007';
UPDATE entity_type_fields SET data_type = 'rollup', storage = 'computed', sort = 4,
       options = '{"rollup":{"of":"mentions","agg":"latest"}}', ai_fill = 0
 WHERE id = 'fdef_00000000000000000000000008'
   AND NOT EXISTS (SELECT 1 FROM entity_field_values v WHERE v.field_id = 'fdef_00000000000000000000000008');
UPDATE entity_type_fields SET sort = 4 WHERE id = 'fdef_00000000000000000000000004';
UPDATE entity_type_fields SET data_type = 'date', sort = 0 WHERE id = 'fdef_0000000000000000000000000A';
UPDATE entity_type_fields SET sort = 1 WHERE id = 'fdef_00000000000000000000000009';
UPDATE entity_type_fields SET field_key = 'date', label = 'Date' WHERE id = 'fdef_0000000000000000000000000C';
UPDATE entity_type_fields SET field_key = 'participants', label = 'Participants', data_type = 'entity_ref',
       options = '{"ref_type":"person","multiple":true}', storage = 'eav'
 WHERE id = 'fdef_0000000000000000000000000E';
UPDATE entity_type_fields SET data_type = 'date', sort = 2 WHERE id = 'fdef_0000000000000000000000000H';
DELETE FROM entity_type_fields
 WHERE id IN ('fdef_00000000000000000000000002', 'fdef_0000000000000000000000000B',
              'fdef_0000000000000000000000000D', 'fdef_0000000000000000000000000G')
   AND NOT EXISTS (SELECT 1 FROM entity_field_values v WHERE v.field_id = entity_type_fields.id);

INSERT OR IGNORE INTO entity_type_fields(id, type_key, field_key, label, data_type, options, storage, sort, sensitive, ai_fill, created_by) VALUES
  -- Person
  ('fdef_00000000000000000000080001', 'person',  'relationship',    'Relationship',    'select',     '{"choices":["colleague","client","friend","family","mentor","other"]}', 'eav', 2, 0, 1, 'system'),
  ('fdef_00000000000000000000080002', 'person',  'first_met',       'First met',       'date',       '{}', 'eav', 3, 0, 1, 'system'),
  ('fdef_00000000000000000000080003', 'person',  'notes_count',     'Notes',           'rollup',     '{"rollup":{"of":"notes","agg":"count"}}', 'computed', 6, 0, 0, 'system'),
  -- Project
  ('fdef_00000000000000000000080010', 'project', 'status',          'Status',          'select',     '{"choices":["idea","active","paused","done","dropped"]}', 'eav', 0, 0, 1, 'system'),
  ('fdef_00000000000000000000080011', 'project', 'started',         'Started',         'date',       '{}', 'eav', 1, 0, 1, 'system'),
  ('fdef_00000000000000000000080012', 'project', 'ended',           'Ended',           'date',       '{}', 'eav', 2, 0, 1, 'system'),
  ('fdef_00000000000000000000080013', 'project', 'space',           'Space',           'select',     '{"choices_from":"spaces"}', 'eav', 3, 0, 1, 'system'),
  ('fdef_00000000000000000000080014', 'project', 'goal',            'Goal',            'text',       '{}', 'eav', 4, 0, 1, 'system'),
  ('fdef_00000000000000000000080015', 'project', 'decisions',       'Decisions',       'rollup',     '{"rollup":{"of":"decisions","agg":"count"}}', 'computed', 5, 0, 0, 'system'),
  ('fdef_00000000000000000000080016', 'project', 'open_directions', 'Open directions', 'rollup',     '{"rollup":{"of":"directions","agg":"count","status":"open"}}', 'computed', 6, 0, 0, 'system'),
  -- Book (author, status, rating exist)
  ('fdef_00000000000000000000080020', 'book',    'started',         'Started',         'date',       '{}', 'eav', 2, 0, 1, 'system'),
  ('fdef_00000000000000000000080021', 'book',    'finished',        'Finished',        'date',       '{}', 'eav', 3, 0, 1, 'system'),
  ('fdef_00000000000000000000080022', 'book',    'highlights',      'Highlights',      'rollup',     '{"rollup":{"of":"highlights","agg":"count"}}', 'computed', 5, 0, 0, 'system'),
  ('fdef_00000000000000000000080023', 'book',    'isbn',            'ISBN',            'text',       '{}', 'eav', 6, 0, 1, 'system'),
  -- Film
  ('fdef_00000000000000000000080030', 'film',    'director',        'Director',        'entity_ref', '{"ref_type":"person"}', 'eav', 0, 0, 1, 'system'),
  ('fdef_00000000000000000000080031', 'film',    'year',            'Year',            'number',     '{}', 'eav', 1, 0, 1, 'system'),
  ('fdef_00000000000000000000080032', 'film',    'watched',         'Watched',         'date',       '{}', 'eav', 2, 0, 1, 'system'),
  ('fdef_00000000000000000000080033', 'film',    'rating',          'Rating',          'rating',     '{"max":5}', 'eav', 3, 0, 0, 'system'),
  ('fdef_00000000000000000000080034', 'film',    'duration',        'Duration',        'duration',   '{}', 'eav', 4, 0, 1, 'system'),
  -- Company
  ('fdef_00000000000000000000080040', 'company', 'industry',        'Industry',        'text',       '{}', 'eav', 0, 0, 1, 'system'),
  ('fdef_00000000000000000000080041', 'company', 'website',         'Website',         'url',        '{}', 'eav', 1, 0, 1, 'system'),
  ('fdef_00000000000000000000080042', 'company', 'relationship',    'Relationship',    'select',     '{"choices":["employer","client","supplier","competitor","other"]}', 'eav', 2, 0, 1, 'system'),
  ('fdef_00000000000000000000080043', 'company', 'people',          'People',          'rollup',     '{"rollup":{"of":"refs","type":"person","field":"organization","agg":"count"}}', 'computed', 3, 0, 0, 'system'),
  -- Meeting (date, participants exist)
  ('fdef_00000000000000000000080050', 'meeting', 'project',         'Project',         'entity_ref', '{"ref_type":"project"}', 'eav', 3, 0, 1, 'system'),
  ('fdef_00000000000000000000080051', 'meeting', 'decisions',       'Decisions',       'rollup',     '{"rollup":{"of":"links","from_type":"decision","rel":"part_of","agg":"count"}}', 'computed', 4, 0, 0, 'system'),
  ('fdef_00000000000000000000080052', 'meeting', 'tasks',           'Tasks',           'rollup',     '{"rollup":{"of":"refs","type":"task","field":"origin","agg":"count"}}', 'computed', 5, 0, 0, 'system'),
  ('fdef_00000000000000000000080053', 'meeting', 'recording',       'Recording',       'checkbox',   '{}', 'eav', 6, 0, 0, 'system'),
  -- Idea (status mirrors the direction of the same statement, 02 §4.3)
  ('fdef_00000000000000000000080060', 'idea',    'status',          'Status',          'select',     '{"choices":["open","tested","held","failed","dropped"],"mirror":"directions.status"}', 'eav', 0, 0, 1, 'system'),
  ('fdef_00000000000000000000080061', 'idea',    'first_seen',      'First seen',      'date',       '{}', 'eav', 1, 0, 1, 'system'),
  ('fdef_00000000000000000000080062', 'idea',    'space',           'Space',           'select',     '{"choices_from":"spaces"}', 'eav', 2, 0, 1, 'system'),
  ('fdef_00000000000000000000080063', 'idea',    'outcome',         'Outcome',         'text',       '{}', 'eav', 3, 0, 1, 'system'),
  -- Task (due, status exist; mirrored from `tasks`, 02 §12)
  ('fdef_00000000000000000000080070', 'task',    'origin',          'Origin',          'entity_ref', '{}', 'eav', 2, 0, 1, 'system'),
  -- Article (url, saved exist)
  ('fdef_00000000000000000000080080', 'article', 'author',          'Author',          'entity_ref', '{"ref_type":"person"}', 'eav', 1, 0, 1, 'system'),
  ('fdef_00000000000000000000080081', 'article', 'read',            'Read',            'checkbox',   '{}', 'eav', 3, 0, 0, 'system'),
  ('fdef_00000000000000000000080082', 'article', 'highlights',      'Highlights',      'rollup',     '{"rollup":{"of":"highlights","agg":"count"}}', 'computed', 4, 0, 0, 'system'),
  -- Place
  ('fdef_00000000000000000000080090', 'place',   'kind',            'Kind',            'select',     '{"choices":["city","venue","office","home","other"]}', 'eav', 0, 0, 1, 'system'),
  ('fdef_00000000000000000000080091', 'place',   'country',         'Country',         'text',       '{}', 'eav', 1, 0, 1, 'system'),
  ('fdef_00000000000000000000080092', 'place',   'visits',          'Visits',          'rollup',     '{"rollup":{"of":"mention_days","agg":"count"}}', 'computed', 2, 0, 0, 'system'),
  -- Tool
  ('fdef_000000000000000000000800A0', 'tool',    'category',        'Category',        'select',     '{"choices":["language","framework","app","service","hardware","other"]}', 'eav', 0, 0, 1, 'system'),
  ('fdef_000000000000000000000800A1', 'tool',    'adopted',         'Adopted',         'date',       '{}', 'eav', 1, 0, 1, 'system'),
  ('fdef_000000000000000000000800A2', 'tool',    'dropped',         'Dropped',         'date',       '{}', 'eav', 2, 0, 1, 'system'),
  ('fdef_000000000000000000000800A3', 'tool',    'verdict',         'Verdict',         'select',     '{"choices":["keep","avoid","unsure"]}', 'eav', 3, 0, 1, 'system'),
  -- Concept
  ('fdef_000000000000000000000800B0', 'concept', 'definition',      'Definition',      'text',       '{}', 'eav', 0, 0, 1, 'system'),
  ('fdef_000000000000000000000800B1', 'concept', 'field',           'Field',           'text',       '{}', 'eav', 1, 0, 1, 'system'),
  ('fdef_000000000000000000000800B2', 'concept', 'related',         'Related',         'entity_ref', '{"ref_type":"concept","multiple":true}', 'eav', 2, 0, 1, 'system');

CREATE INDEX idx_collections_updated ON collections(updated_at DESC);

INSERT OR IGNORE INTO source_kinds(kind, family, live, label, builtin) VALUES
  ('cortex_collections', 'capture', 1, 'Collections', 1);
