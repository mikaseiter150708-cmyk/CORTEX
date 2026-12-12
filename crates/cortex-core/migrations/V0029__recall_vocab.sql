-- 05 §18.2 step 9 and §18.10: the recall engine reads the document frequency of each query term
-- from the full-text index, so terms that occur in a large share of all records (and add almost
-- nothing to a BM25 rank) can be left out of the OR query that would otherwise touch most of the
-- record. `fts5vocab` is a read-only view onto the index of `fts_records`; it stores nothing.
CREATE VIRTUAL TABLE fts_records_vocab USING fts5vocab(fts_records, 'row');
