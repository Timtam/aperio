-- 0065: the colour of a changed occurrence is kept under one spelling of its slot.
--
-- `event_color_overrides.event_id` names an occurrence by its series and the instant the
-- series has it at. Exchange's ids write that instant with `+00:00`, all others with `Z`,
-- so the colour of a series copied from one into the other was not found again. It is
-- written and looked up with `Z` from now on; the rows of before follow.
UPDATE OR REPLACE event_color_overrides
   SET event_id = substr(event_id, 1, length(event_id) - 6) || 'Z'
 WHERE event_id LIKE '%::rid::%+00:00';
