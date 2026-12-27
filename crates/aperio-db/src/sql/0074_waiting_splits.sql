-- "This and all following" waits: one change creates the new part (tail_id), another cuts the
-- series ahead of it (cut_id), and goes only once the new part stands.
CREATE TABLE series_splits (
    cut_id     TEXT PRIMARY KEY REFERENCES write_operations(id) ON DELETE CASCADE,
    tail_id    TEXT NOT NULL,
    -- The occurrence the new part begins with, in milliseconds.
    slot_ms    INTEGER NOT NULL,
    -- The series as it was when it was split, and the occurrences that stood apart of it.
    seen_json  TEXT NOT NULL,
    apart_json TEXT NOT NULL,
    -- Whether the new part stands, and what it was created as.
    stands     INTEGER NOT NULL DEFAULT 0,
    tail_json  TEXT
);
CREATE INDEX series_splits_tail ON series_splits (tail_id);
