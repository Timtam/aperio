-- What the service of a meeting was told last of its event: the title, and when it begins and
-- ends (RFC 3339). NULL where nobody wrote it down. The title and the start beside them are
-- those the event has now.
ALTER TABLE event_meetings ADD COLUMN said_title TEXT;
ALTER TABLE event_meetings ADD COLUMN said_start TEXT;
ALTER TABLE event_meetings ADD COLUMN said_end TEXT;
-- 1 from when a new event stands at its provider until its meeting took what became of the
-- event while that waited.
ALTER TABLE event_meetings ADD COLUMN came INTEGER;
