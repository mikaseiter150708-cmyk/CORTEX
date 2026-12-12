-- 04 S11: an embedding is kept as little-endian f32 (setting `embedding_storage = 'f32'`, the default
-- below 300,000 chunks). `v_i8` + `scale` of 03 §9.3 stay and are always written; `v_f32` is NULL when
-- the setting is 'int8'.
ALTER TABLE chunk_vectors ADD COLUMN v_f32 BLOB NULL CHECK (v_f32 IS NULL OR length(v_f32) % 4 = 0);
