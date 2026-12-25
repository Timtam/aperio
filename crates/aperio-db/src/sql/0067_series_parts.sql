-- A new series may bring occurrences that differ from it, each an event of its own. They are
-- created with it, so they wait with it.
ALTER TABLE write_operations ADD COLUMN occurrences_json TEXT;
