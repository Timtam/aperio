-- What the service of a series' meeting was told last of how it repeats: the rule and the zone
-- whose clock that runs on, and the dates that are different, as JSON. NULL where it was made
-- as a single meeting, and where no date was told to be different.
ALTER TABLE event_meetings ADD COLUMN said_rule TEXT;
ALTER TABLE event_meetings ADD COLUMN said_zone TEXT;
ALTER TABLE event_meetings ADD COLUMN said_apart TEXT;
