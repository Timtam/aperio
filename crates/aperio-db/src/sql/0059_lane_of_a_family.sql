-- 0059: what holds only one kind of an account's changes (stage 6 of the pending
-- changes, DESIGN-write-operations.md §9.5, 0056). A provider may be busy with
-- contacts alone, and the tasks of the same account go on.
--
--   scope        'account' for what holds all of them, or the family its provider
--                was busy with, by the words of account_gates (0054).
CREATE TABLE write_lanes_by_scope (
    account_id     TEXT    NOT NULL,
    scope          TEXT    NOT NULL DEFAULT 'account',
    paused         INTEGER NOT NULL DEFAULT 0,
    failures       INTEGER NOT NULL DEFAULT 0,
    not_before_ms  INTEGER,
    anchored_at_ms INTEGER,
    last_error     TEXT,
    PRIMARY KEY (account_id, scope)
);
INSERT INTO write_lanes_by_scope
       (account_id, paused, failures, not_before_ms, anchored_at_ms, last_error)
SELECT account_id, paused, failures, not_before_ms, anchored_at_ms, last_error
  FROM write_lanes;
DROP TABLE write_lanes;
ALTER TABLE write_lanes_by_scope RENAME TO write_lanes;
