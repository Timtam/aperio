import { duplicateFailedSentence } from '@aperio/shared';

import { copyTask } from '../api/client';
import type { Task } from '../api/types';
import { withWaiting } from '../state/waitingWords';

// ────────────────────────────────────────────────────────────────────────────
// Duplicate a task — used by Ctrl+D, no dialog needed. An appointment:
// `useDuplicateEvent`.
// ────────────────────────────────────────────────────────────────────────────

/** A flat copy in the same list, with its section and its people. It may wait. */
export async function duplicateTask(task: Task): Promise<Task> {
  const { rows } = await copyTask({ task });
  return rows[0].task;
}

/**
 * Ctrl+D and the context menu's Duplicate on a task: a flat copy in the same
 * list, said either way — a failure in words, never an unhandled rejection or
 * the console alone (decision 273). The list reads again both ways: the copy
 * shows at once, and one that may stand shows on the next read.
 */
export async function duplicateTaskAndSay(
  task: Task,
  {
    announce,
    invalidateData,
    t,
  }: {
    announce: (message: string) => void;
    invalidateData: () => void;
    t: (key: string, values?: Record<string, unknown>) => string;
  },
): Promise<void> {
  try {
    const created = await duplicateTask(task);
    invalidateData();
    announce(await withWaiting(t('actions.duplicated', { title: task.title }), [created], t));
  } catch (err) {
    invalidateData();
    announce(duplicateFailedSentence(err, task.title, t));
  }
}
