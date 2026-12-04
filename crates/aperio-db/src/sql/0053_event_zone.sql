-- 0053: the time zone moves from the repeat rule onto the event
-- (DESIGN-event-time-zone.md, T1).
--
-- `events.rrule_tzid` held the zone a series expands in. It becomes
-- `events.tzid`, the zone of the start, and `events.end_tzid` is new: the
-- zone of the end. Until now only a series carried a zone, and a series' end
-- runs on its start's clock, so the end zone starts out as the start zone.
ALTER TABLE events RENAME COLUMN rrule_tzid TO tzid;
ALTER TABLE events ADD COLUMN end_tzid TEXT;
UPDATE events SET end_tzid = tzid WHERE tzid IS NOT NULL;

-- The cached copies of external events carry the zone inside the rule
-- (`recurrence.tzid`). Lift it onto the event (`tzid` and `end_tzid`), so a
-- cached series keeps its clock: the adapters now read it there, a delta
-- sync does not re-send an unchanged series, and a save of the cached copy
-- would otherwise hand the server a series without its zone. Every payload
-- is JSON: the search triggers of 0027 read it on each write.
UPDATE cache_events
SET payload = json_remove(
        json_set(
            payload,
            '$.tzid', json_extract(payload, '$.recurrence.tzid'),
            '$.end_tzid', json_extract(payload, '$.recurrence.tzid')
        ),
        '$.recurrence.tzid'
    )
WHERE json_type(payload, '$.recurrence.tzid') IS NOT NULL;
