-- 0064: a new item that takes the place of another waits with what it replaces (stage 8
-- of the pending changes, DESIGN-write-operations.md §9.5).
--
-- An occurrence that is to stand on its own is a new event, and the series loses its
-- slot. Where the new event cannot be created yet, the slot goes once that stands, and
-- not before: until then nothing is said to the provider of the series, and the
-- occurrence is only not shown here any more. Discarding the new event brings it back.
--
-- `item_id` is the key the changes of the replaced item are kept under, `made_for` what
-- its account was when this was asked for, and `item_json` how its provider had the item
-- then.
CREATE TABLE replaced_items (
    operation_id TEXT NOT NULL PRIMARY KEY
                      REFERENCES write_operations (id) ON DELETE CASCADE,
    account_id   TEXT NOT NULL,
    list_id      TEXT NOT NULL,
    item_id      TEXT NOT NULL,
    made_for     TEXT,
    item_json    TEXT NOT NULL
);

CREATE INDEX idx_replaced_items_list ON replaced_items (account_id, list_id);
