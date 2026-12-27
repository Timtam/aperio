-- An event waits to be created in another calendar like a task does in another list (0072).
-- What an original is: once nothing creates its copy any more, only this row knows.
ALTER TABLE replaced_items ADD COLUMN subject TEXT NOT NULL DEFAULT 'task';
UPDATE replaced_items SET subject = 'event'
 WHERE operation_id IN (SELECT id FROM write_operations WHERE kind LIKE 'event.%');
-- The occurrences of a series that differ from it, as its provider had them when it was moved.
ALTER TABLE replaced_items ADD COLUMN apart_json TEXT;
-- What became of a series that waits to be moved, which only you can judge.
ALTER TABLE write_operations ADD COLUMN since_json TEXT;
