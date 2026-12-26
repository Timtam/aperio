-- A task that waits to be created in another list takes the place of the one it was moved from
-- (0064), and so does each subtask that goes along. A task goes only after all below it: until
-- the last of those stands in the other list, the original of one above is left to the change
-- that creates it. So one change may let go of several.
CREATE TABLE replaced_items_new (
    id           INTEGER PRIMARY KEY,
    -- The change that creates what takes its place, or something below that. NULL: it stands,
    -- and the original on this device is to be deleted now.
    operation_id TEXT REFERENCES write_operations (id) ON DELETE CASCADE,
    -- 0: the change creates something below what takes its place.
    own          INTEGER NOT NULL DEFAULT 1,
    account_id   TEXT NOT NULL,
    list_id      TEXT NOT NULL,
    item_id      TEXT NOT NULL,
    made_for     TEXT,
    item_json    TEXT NOT NULL
);
INSERT INTO replaced_items_new (operation_id, account_id, list_id, item_id, made_for, item_json)
    SELECT operation_id, account_id, list_id, item_id, made_for, item_json FROM replaced_items;
DROP TABLE replaced_items;
ALTER TABLE replaced_items_new RENAME TO replaced_items;
CREATE INDEX idx_replaced_items_list ON replaced_items (account_id, list_id);
CREATE INDEX idx_replaced_items_operation ON replaced_items (operation_id);

-- Where the item was that the new one of a change takes the place of, and its id there: the
-- change says so for as long as it is in the list, also once nothing is left to delete.
ALTER TABLE write_operations ADD COLUMN origin_list TEXT;
ALTER TABLE write_operations ADD COLUMN origin_item TEXT;

-- The items whose place another takes: none of them is shown. The states are those in which a
-- change may still arrive (`OperationState::is_open`).
CREATE VIEW moved_away AS
    SELECT r.account_id, r.list_id, r.item_id
      FROM replaced_items r LEFT JOIN write_operations o ON o.id = r.operation_id
     WHERE r.operation_id IS NULL
        OR (o.queued = 1 AND o.state IN ('waiting', 'sending', 'question'));
