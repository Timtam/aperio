/** A task's save as a surface hands it on. */

import type { SavedBy, Task } from './types';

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
