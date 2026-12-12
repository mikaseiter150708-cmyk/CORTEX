-- spec/16 Schema-Ergänzungen (anatomy regions, group → region assignment, camera bookmarks), adapted to
-- 03 conventions (D-029): STRICT, speaking region keys (like built-in entity types), times as INTEGER
-- UTC ms, camera JSON checked, bookmark ids `cbm_`.
CREATE TABLE anatomy_regions (
  region_id    TEXT    PRIMARY KEY CHECK (region_id GLOB '[a-z]*' AND length(region_id) <= 80),
  kind         TEXT    NOT NULL CHECK (kind IN ('cortex_region','deep_structure','spinal_segment','nerve','tract')),
  display_name TEXT    NOT NULL,                     -- anatomical name (atlas, English)
  mesh_ref     TEXT    NOT NULL,                     -- region key inside assets/anatomy/anatomy.json
  sort         INTEGER NOT NULL DEFAULT 0            -- stable order for automatic assignment
) STRICT;

CREATE TABLE anatomy_assignment (
  group_kind TEXT    NOT NULL CHECK (group_kind IN ('space','folder','project','source')),
  group_id   TEXT    NOT NULL,
  region_id  TEXT    NOT NULL REFERENCES anatomy_regions(region_id) ON DELETE CASCADE,
  pinned     INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0,1)),   -- set by the human, never moved
  assigned_at INTEGER NOT NULL,
  PRIMARY KEY (group_kind, group_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_anatomy_assignment_region ON anatomy_assignment(region_id);

CREATE TABLE camera_bookmarks (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'cbm_*' AND length(id) = 30),
  view        TEXT    NOT NULL,                      -- form or answer name
  name        TEXT    NOT NULL,
  camera_json TEXT    NOT NULL CHECK (json_valid(camera_json)),   -- target, distance, yaw, pitch, roll, fov
  created_at  INTEGER NOT NULL,
  UNIQUE (view, name)
) STRICT;
