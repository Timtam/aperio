import { sameTaskDay, standsAsPlanned } from './dayStart';
import { LEFT_ALONE, writeAll } from './eventWriteError';
import type { Task } from './types';

/**
 * What a silent day-start batch (the deadline pin, then the carry-over) reads
 * and writes through. It writes one task after the other, so a write can go out
 * long after the batch planned it: each one asks again first.
 */
export interface SilentBatchDeps {
  /** The task as the app holds it now, or `null` once it is gone: the batch
   *  writes onto this copy, so a change saved while it wrote earlier tasks is
   *  kept, and it sees what an earlier write of its own pass did. */
  current: (task: Task) => Promise<Task | null>;
  /** Whether a dialog or a screen has the task open: its save would undo the
   *  batch's write, or be undone by it. */
  isOpen: (task: Task) => boolean;
  /** Save the task as the fresh read (`before`) and the change left it. */
  write: (task: Task, before: Task) => Promise<Task>;
}

/**
 * Write a silent batch: `change` applied to a fresh read of each target, one
 * after the other (`writeAll`), where a failure lets the other tasks go. What a
 * provider cannot take now is kept on this device. A task that is gone, in
 * another list, open (asked after the read, right before the write), or no
 * longer as the batch planned it (`standsAsPlanned`) is left alone (`left`
 * counts them), and so is one whose day the change would leave as it is:
 * nothing to write, nothing to count or take back.
 *
 * What was written comes back (the planned copies), with the task as the write
 * left it (`saved`), in the same order — under the id the provider gave it,
 * which Exchange changes on every save —, and the failure, if any: nobody waits
 * for it, so the list of the pending changes says it.
 */
export async function writeSilentBatch(
  targets: readonly Task[],
  change: (task: Task) => Task,
  deps: SilentBatchDeps,
): Promise<{ written: Task[]; saved: Task[]; left: number; failure: unknown }> {
  let left = 0;
  const { landed: written, saved, failure } = await writeAll<Task, Task>(
    'batch',
    targets,
    async (task) => {
      const now = await deps.current(task);
      if (
        now == null ||
        now.list_id !== task.list_id ||
        deps.isOpen(task) ||
        !standsAsPlanned(now, task)
      ) {
        left += 1;
        return LEFT_ALONE;
      }
      const copy = change(now);
      if (sameTaskDay(copy.scheduled_date, now.scheduled_date)) return LEFT_ALONE;
      return deps.write(copy, now);
    },
  );
  return { written, saved, left, failure };
}
