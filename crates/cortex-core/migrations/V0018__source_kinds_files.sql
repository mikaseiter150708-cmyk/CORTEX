-- The file kinds of spec/04_import.md §15.0 (rows 10, 18, 26–29).
-- spec/03_datenmodell.md §8.1 demands that the seed carries every `sources.kind` that 04 uses (T-08);
-- V0002 carried older names for them (`markdown_vault`, `file_pdf`, …), which stay as they are. D-046.
INSERT OR IGNORE INTO source_kinds(kind, family, live, label, builtin) VALUES
  ('markdown', 'notes', 1, 'Markdown folder', 1),
  ('obsidian', 'notes', 1, 'Obsidian vault',  1),
  ('docx',     'files', 1, 'Word document',   1),
  ('pdf',      'files', 1, 'PDF',             1),
  ('image',    'files', 1, 'Image',           1),
  ('csv',      'files', 0, 'CSV',             1),
  ('text',     'files', 1, 'Text file',       1);
