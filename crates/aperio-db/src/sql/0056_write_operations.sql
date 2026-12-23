-- 0056: changes that wait for their provider (stage 4 of the pending changes,
-- DESIGN-write-operations.md §3.3, §9.4.2).
--
-- A change a provider cannot take just now is kept here and sent later. The
-- rows stay on this device: never synced, not in the snapshot, not in the event
-- log, so no two devices carry out the same change (E6, §9.4.8). Times are
-- milliseconds since the Unix epoch. New tables only: nothing existing changes.
--
-- One row per change, in the order they were made. No foreign key on the
-- account: where that goes, the change is given up and stays readable (E9).
--   kind         what it does (OperationKind)
--   state        where it stands (OperationState)
--   item_id      the provider's own id of the item, without the parts that
--                change with every version (an Exchange ChangeKey)
--   title        the item's title, to name the change even where a later build
--                cannot read the rest
--   version      of the three JSON columns after it
--   base_json    the provider's copy the change was made from
--   target_json  the item as it was saved; NULL for a deletion
--   fields_json  the fields that were changed, by name
--   queued       0 while the save itself still waits for its first answer: it
--                is not shown as waiting then
--   unsure       1 once a request went out whose answer never came, until the
--                item was read again
--   outdated     1 once the provider said it has another version, until the
--                item was read again
--   after_id     the change of the same item that has to arrive first
--   failures     in a row, for Aperio's own pause
--   not_before_ms, anchored_at_ms  that pause, read as the account gate reads
--                its own (0054)
--   sent_by      the running Aperio whose request is on its way
--   last_error   what the provider said, as facts without its text (WriteError)
--   made_for     which account it was made for, as a digest of that account's
--                settings: changed since, it may be another account by now
--   account_name the account's name, kept when the account goes
--   announced    1 once you were told where it ended
CREATE TABLE write_operations (
    seq            INTEGER PRIMARY KEY AUTOINCREMENT,
    id             TEXT    NOT NULL UNIQUE,
    account_id     TEXT    NOT NULL,
    kind           TEXT    NOT NULL,
    state          TEXT    NOT NULL,
    list_id        TEXT    NOT NULL,
    item_id        TEXT    NOT NULL,
    title          TEXT    NOT NULL,
    version        INTEGER NOT NULL,
    base_json      TEXT    NOT NULL,
    target_json    TEXT,
    fields_json    TEXT    NOT NULL,
    queued         INTEGER NOT NULL,
    unsure         INTEGER NOT NULL DEFAULT 0,
    outdated       INTEGER NOT NULL DEFAULT 0,
    after_id       TEXT,
    failures       INTEGER NOT NULL DEFAULT 0,
    not_before_ms  INTEGER,
    anchored_at_ms INTEGER,
    sent_by        TEXT,
    last_error     TEXT,
    made_for       TEXT,
    account_name   TEXT,
    announced      INTEGER NOT NULL DEFAULT 0,
    created_at_ms  INTEGER NOT NULL,
    changed_at_ms  INTEGER NOT NULL
);
CREATE INDEX write_operations_item ON write_operations (account_id, list_id, item_id);

-- What holds all changes of an account: Aperio's own pause where the provider
-- was busy without naming a wait, could not be reached or wants a new sign-in
-- (a named wait is the account gate's, 0054), and yours (`paused`).
CREATE TABLE write_lanes (
    account_id     TEXT    NOT NULL PRIMARY KEY,
    paused         INTEGER NOT NULL DEFAULT 0,
    failures       INTEGER NOT NULL DEFAULT 0,
    not_before_ms  INTEGER,
    anchored_at_ms INTEGER,
    last_error     TEXT
);

-- Which running Aperio sends them: one at a time on this database (F8). A holder
-- that stopped without letting go loses it once the time has passed.
CREATE TABLE write_lease (
    one           INTEGER NOT NULL PRIMARY KEY CHECK (one = 1),
    holder        TEXT    NOT NULL,
    expires_at_ms INTEGER NOT NULL
);
