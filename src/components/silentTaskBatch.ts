import { invoke } from '@tauri-apps/api/core';

import { writeAll } from '@aperio/shared';

import type { Task } from '../api/types';
import type { DialogMode } from '../state/DialogState';

/**
 * What a silent day-start batch (the carry-over, the deadline pin) reads
 * right before each of its writes. The batch writes one task after the other,
 * so a write can go out long after the batch planned it.
 */
export interface SilentBatchReads {
  /** A busy provider holds back the rest of its account (`writeAll`). */
  laneOf: (task: Task) => string;
  /** The store's copy of the task now, else the planned one: a change saved
   *  while the batch wrote earlier tasks is kept, never written over with the
   *  copy the batch planned from. */
  latest: (task: Task) => Task;
  /** Whether a dialog has the task open: its save would undo the batch's
   *  write, or be undone by it, so the batch leaves the task alone. */
  isOpen: (task: Task) => boolean;
}

/** The task a dialog has open, if it has one. */
function taskOpenIn(mode: DialogMode): Task | null {
  return 'task' in mode ? mode.task : null;
}

/**
 * {@link SilentBatchReads} over what the checker renders with: the refs it keeps
 * current, and the lanes of its task lists.
 */
export function silentBatchReads(
  tasksNow: { readonly current: readonly Task[] },
  dialogNow: { readonly current: DialogMode },
  laneOf: (task: Task) => string,
): SilentBatchReads {
  return {
    laneOf,
    latest: (task) =>
      tasksNow.current.find((now) => now.id === task.id && now.list_id === task.list_id) ??
      task,
    isOpen: (task) => {
      const open = taskOpenIn(dialogNow.current);
      return open != null && open.id === task.id && open.list_id === task.list_id;
    },
  };
}

/**
 * Write a silent batch: `change` applied to each target's latest copy, one
 * after the other (`writeAll`): a failure lets the other tasks go, a busy
 * provider holds back the rest of its account. A task open in a dialog is
 * left alone. What was written comes back, and the failure, if any.
 */
export async function writeSilentBatch(
  targets: readonly Task[],
  change: (task: Task) => Task,
  reads: SilentBatchReads,
): Promise<{ written: Task[]; failure: unknown }> {
  const left = new Set<Task>();
  const { landed, failure } = await writeAll(
    'batch',
    targets,
    (task) => {
      if (reads.isOpen(task)) {
        left.add(task);
        return Promise.resolve();
      }
      return invoke<Task>('update_task', { task: change(reads.latest(task)) });
    },
    { laneOf: reads.laneOf },
  );
  return { written: landed.filter((task) => !left.has(task)), failure };
}
