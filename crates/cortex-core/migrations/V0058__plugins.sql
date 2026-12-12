-- Phase 8 (02 §10, 07 §8.8; D-079): the plugin API. `plugins` and `plugin_state` exist since V0003
-- (02 and 07 merged, D-004); the state of 02 §10.1 is read from them — `installed` = no yes yet
-- (`granted_at IS NULL`), `enabled`/`disabled` = `enabled` — and this adds why a plugin was
-- switched off (`memory`, `cpu`, `rate`, `writes`, `crashed`, `changed`, `by_you`), shown in
-- Settings → Plugins and the status line.
ALTER TABLE plugins ADD COLUMN disabled_reason TEXT NULL;
