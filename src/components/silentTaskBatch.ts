
import { goesBy, lastingKey, LEFT_ALONE, sameTaskDay, standsAsPlanned, writeAll } from '@aperio/shared';

import { getTaskById, getTasks, updateTask } from '../api/client';
import type { Task } from '../api/types';
import type { DialogMode } from '../state/DialogState';

/**
 * What a silent day-start pass (the deadline pin, then the carry-over) reads
 * right before each of its writes. The pass writes one task after the other,
 * so a write can go out long after the pass planned it.
 */
export interface SilentBatchReads {
  /** A busy provider holds back the rest of its account (`writeAll`). */
  laneOf: (task: Task) => string;
  /** The task as the app holds it now (`readTaskNow`), or `null` once it is
   *  gone: the batch writes onto this copy, so a change saved while it wrote
   *  earlier tasks is kept, and it sees what an earlier write of its own
   *  pass did. */
  current: (task: Task) => Promise<Task | null>;
  /** Whether a dialog has the task open: its save would undo the batch's
   *  write, or be undone by it, so the batch leaves the task alone. */
  isOpen: (task: Task) => boolean;
}

/**
 * A task as the app holds it now, read afresh as the phone reads it
 * (`getTaskById` there): a local task by its id, an external one from its
 * list's copy, which every write updates (`update_task` writes through). Not
 * the window's store: that catches up only after a refetch, and holds only the
 * lists on show. `null` when it is gone, or the read fails.
 */
export async function readTaskNow(task: Pick<Task, 'id' | 'list_id'>): Promise<Task | null> {
  const local = await getTaskById(task.id).catch(() => null);
  if (local != null) return local;
  const tasks = await getTasks(task.list_id).catch(() => null);
  return tasks?.find((now) => goesBy(now, task.id)) ?? null;
}

/** The task a dialog frame has open, if it has one. */
function taskOpenIn(mode: DialogMode): Task | null {
  switch (mode.kind) {
    case 'task':
    case 'planTask':
      return mode.task;
    case 'moveCopy':
      return mode.target.kind === 'task' ? mode.target.task : null;
    default:
      return null;
  }
}

/** The same task: one id in one list, or one Aperio's own name for it. */
function sameTask(a: Task, b: Task): boolean {
  return a.list_id === b.list_id && (a.id === b.id || lastingKey(a) === lastingKey(b));
}

/**
 * {@link SilentBatchReads} over what the checker renders with: every open
 * dialog frame, kept current in a ref (not only the top one: an editor under a
 * write's wait is still open), and the lanes of its task lists.
 */
export function silentBatchReads(
  dialogNow: { readonly current: readonly DialogMode[] },
  laneOf: (task: Task) => string,
): SilentBatchReads {
  return {
    laneOf,
    current: readTaskNow,
    isOpen: (task) =>
      dialogNow.current.some((frame) => {
        const open = taskOpenIn(frame);
        return open != null && sameTask(open, task);
      }),
  };
}

/**
 * Write a silent batch, as the phone does (`mobile/src/state/silentTaskBatch.ts`):
 * `change` applied to a fresh read of each target (`current`), one after the
 * other (`writeAll`): a failure lets the other tasks go, a busy provider holds
 * back the rest of its account. A task that is gone, in another list, open in
 * a dialog (asked after the read, right before the write), or no longer as the
 * batch planned it (`standsAsPlanned`) is left alone, and so is one whose day
 * the change would leave as it is: nothing to write, nothing to count or take
 * back. Each write that lands is told (`landed`): the window reads its tasks
 * again, so a dialog opened on one of them meanwhile starts from what the
 * batch wrote. What was written comes back (the planned copies), with the
 * task as the write left it, in the same order — under the id the provider
 * gave it, which Exchange changes on every save —, and the failure, if any:
 * nobody waits for it, so the list of the pending changes says it.
 */
export async function writeSilentBatch(
  targets: readonly Task[],
  change: (task: Task) => Task,
  reads: SilentBatchReads,
  landed?: () => void,
): Promise<{ written: Task[]; sent: Task[]; failure: unknown }> {
  const { landed: written, saved: sent, failure } = await writeAll<Task, Task>(
    'batch',
    targets,
    async (task) => {
      const now = await reads.current(task);
      if (
        now == null ||
        now.list_id !== task.list_id ||
        reads.isOpen(task) ||
        !standsAsPlanned(now, task)
      ) {
        return LEFT_ALONE;
      }
      const copy = change(now);
      if (sameTaskDay(copy.scheduled_date, now.scheduled_date)) return LEFT_ALONE;
      const saved = await updateTask(copy, { before: now, mayWait: true, by: 'aperio' });
      landed?.();
      return saved;
    },
    { laneOf: reads.laneOf, canWait: () => true },
  );
  return { written, sent, failure };
}
