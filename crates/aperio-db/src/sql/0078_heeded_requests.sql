-- 0078: the requests from outside the app that were carried out.
--
-- A tick on the home screen's widget is kept in a file until Aperio has carried it
-- out. Where Aperio ends in between, the file is read again, and the tick would count
-- once more: on to the next status, or to the next turn of a repeating task. Its id is
-- kept here as the tick goes out, on this device alone.
CREATE TABLE heeded_requests (
    request      TEXT PRIMARY KEY NOT NULL,
    heeded_at_ms INTEGER NOT NULL
);
