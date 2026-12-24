import {
  errorWireText,
  LEFT_ALONE,
  sameTaskDay,
  standsAsPlanned,
  writeAll,
} from '@aperio/shared';
import type { Task } from '@aperio/shared';

/**
 * What a silent day-start batch (the carry-over, the deadline pin) reads and
 * writes through, one task after the other. The batch can go out long after
 * it planned, so each write asks again first, as on the desktop
 * (`src/components/silentTaskBatch.ts`).
 */
export interface SilentBatchDeps {
  /** The account whose provider takes a write (`writeAll`). */
  laneOf: (task: Task) => string;
  /** A fresh read of the task, or `null` once it is gone. */
  current: (task: Task) => Promise<Task | null>;
  /** Whether a screen has the task open: its save would undo the batch's
   *  write, or be undone by it. */
  isOpen: (task: Task) => boolean;
  /** Save the task as the fresh read (`before`) and the change left it. */
  write: (task: Task, before: Task) => Promise<Task>;
  log: (level: 'info' | 'warn', line: string) => void;
}

/**
 * Write a silent batch as the desktop does (`writeAll`): `change` applied to
 * a fresh read of each target, one task after the other; a failure is logged,
 * said by the list of the pending changes, and lets the other tasks go. What
 * the provider cannot take now is kept on this device, as on the desktop. A
 * task that is gone, in another list, open on a screen (asked after the read,
 * right before the write, as on the desktop), or no longer as the batch planned
 * it (`standsAsPlanned`) is left alone, and so is one whose day the change would
 * leave as it is. What was written comes back (the planned copies, and the
 * tasks as `saved`), and the failure, if any.
 */
export async function writeSilentBatch(
  what: string,
  targets: readonly Task[],
  change: (task: Task) => Task,
  deps: SilentBatchDeps,
): Promise<{ written: Task[]; saved: Task[]; failure: unknown }> {
  const left = new Set<Task>();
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
        left.add(task);
        return LEFT_ALONE;
      }
      const copy = change(now);
      if (sameTaskDay(copy.scheduled_date, now.scheduled_date)) return LEFT_ALONE;
      return deps.write(copy, now);
    },
    { laneOf: deps.laneOf, canWait: () => true },
  );
  if (failure !== null) {
    deps.log(
      'warn',
      `day-start: ${what} wrote ${written.length} of ${targets.length}: ${errorWireText(failure)}`,
    );
  }
  if (left.size > 0) {
    deps.log('info', `day-start: ${what} left ${left.size} task(s) alone (open or changed)`);
  }
  return { written, saved, failure };
}
