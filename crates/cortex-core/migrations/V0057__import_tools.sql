-- Phase 8 (02 §1, 04 §15; D-079): importers for the comparison tools. Every `sources.kind` an
-- importer uses must be in the seed (03 §8.1, T-08). `notion`, `day_one`, `kindle` and `readwise`
-- are there since V0002; the families group what dedupes across sources (04 §6.3): Kindle,
-- Readwise and Pocket are `reading`, the task apps `tasks`.
INSERT OR IGNORE INTO source_kinds(kind, family, live, label, builtin) VALUES
  ('tana',       'notes',   0, 'Tana',         1),
  ('capacities', 'notes',   0, 'Capacities',   1),
  ('logseq',     'notes',   0, 'Logseq graph', 1),
  ('roam',       'notes',   0, 'Roam Research', 1),
  ('heptabase',  'notes',   0, 'Heptabase',    1),
  ('mem',        'notes',   0, 'Mem',          1),
  ('reflect',    'notes',   0, 'Reflect',      1),
  ('mymind',     'notes',   0, 'mymind',       1),
  ('pocket',     'reading', 0, 'Pocket',       1),
  ('todoist',    'tasks',   0, 'Todoist',      1),
  ('things',     'tasks',   0, 'Things',       1);
