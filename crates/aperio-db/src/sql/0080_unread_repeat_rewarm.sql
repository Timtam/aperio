-- 0080: read the tasks of every provider once more.
--
-- A task whose repeat Aperio cannot read says so since (`Task::unread_repeat`).
-- The cached copies say nothing of it: they look like tasks that happen once,
-- and completing one would be taken for the end of it. A delta sync does not
-- send an unchanged task again, so what was read so far is forgotten, and the
-- next read takes all of them. They stay in sight until then.
DELETE FROM cache_sync_state WHERE scope = 'tasks';
