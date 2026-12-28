import { eventAnew, type Task } from '@aperio/shared';

import {
  createEvent,
  detachOccurrence,
  getEventById,
  getWholeSeries,
  updateEvent,
} from '../api/calendar';
import { updateTask } from '../api/client';

/** Moving, copying and duplicating an event (`eventAnew`): the Move/Copy screen and
 *  "Duplicate" in the calendar lists. */
export const { prepareWrite, moveOrCopyEvent } = eventAnew({
  getEventById,
  getWholeSeries,
  create: createEvent,
  update: updateEvent,
  detach: detachOccurrence,
});

/**
 * Pull a deferred task into the active backlog now by clearing its
 * `resurface_date` (DESIGN §9.12) — the mobile twin of the desktop's "Bring to
 * backlog" chip action. The existing update bridge writes `resurface_date`
 * verbatim, so a null clears it (no dedicated bridge needed).
 */
export async function surfaceTaskNow(task: Task): Promise<Task> {
  return updateTask({ ...task, resurface_date: null }, { before: task });
}
