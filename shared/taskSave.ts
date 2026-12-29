/** A task's save as a surface hands it on, and whether an item is on its way out. */

import type { CalendarEvent, Contact, SavedBy, Task } from './types';

/** What a surface says beside the task it saves. */
export interface TaskSave {
  /** The task as the surface showed it. What differs from it is what you
   *  changed; the rest goes out as Aperio has it by then, so a save never
   *  undoes what another one did meanwhile. */
  before: Task;
  /** Who makes it; you, where nothing else is said. Turned away, one that Aperio
   *  makes by itself or that you made on the widget stays in the list of the
   *  pending changes, which says so. The save fails all the same; something new
   *  comes back as the list has it (`not_saved`). */
  by?: SavedBy;
}

/** Whether `item` is on its way out, its deletion still to arrive or to be
 *  decided on: written again it would stay, and a task counts for its family no
 *  more (the core's `is_leaving`). */
export const isLeaving = (item: Pick<Task | Contact | CalendarEvent, 'pending'>): boolean =>
  item.pending === 'deleting' || item.pending === 'deletion_question';
