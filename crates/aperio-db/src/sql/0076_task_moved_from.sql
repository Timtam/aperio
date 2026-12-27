-- The days the turn of a repeating task had before it was carried over, dragged or put off, as
-- JSON (`MovedFrom`). Its repeat goes on from those. NULL: it was not.

ALTER TABLE tasks
    ADD COLUMN moved_from TEXT;

-- What of that the other device noted of the day a conflict is about (`MovedDay`). NULL: it
-- chose that day, or did not say.
ALTER TABLE sync_conflicts
    ADD COLUMN remote_moved TEXT;
