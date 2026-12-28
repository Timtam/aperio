
import { goesBy, lastingKey, type SilentBatchDeps } from '@aperio/shared';

import { getTaskById, getTasks, updateTask } from '../api/client';
import type { Task } from '../api/types';
import type { DialogMode } from '../state/DialogState';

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
 * What the silent day-start batches read and write through (`writeSilentBatch`),
 * over every open dialog frame, kept current in a ref (not only the top one: an
 * editor under a write's wait is still open). Each write that lands is told
 * (`landed`): the window reads its tasks again, so a dialog opened on one of them
 * meanwhile starts from what the batch wrote.
 */
export function silentBatchDeps(
  dialogNow: { readonly current: readonly DialogMode[] },
  landed: () => void,
): SilentBatchDeps {
  return {
    current: readTaskNow,
    isOpen: (task) =>
      dialogNow.current.some((frame) => {
        const open = taskOpenIn(frame);
        return open != null && sameTask(open, task);
      }),
    write: async (task, before) => {
      const saved = await updateTask(task, { before, by: 'aperio' });
      landed();
      return saved;
    },
  };
}
