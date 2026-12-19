import { invoke } from '@tauri-apps/api/core';

import { standsAsPlanned, writeAll } from '@aperio/shared';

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
  /** The store's copy of the task now, or `null` once it is gone or in
   *  another list: the batch writes onto this copy, so a change saved while
   *  it wrote earlier tasks is kept. */
  current: (task: Task) => Task | null;
  /** Whether a dialog has the task open: its save would undo the batch's
   *  write, or be undone by it, so the batch leaves the task alone. */
  isOpen: (task: Task) => boolean;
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

/** The same task: one id in one list. */
function sameTask(a: Task, b: Task): boolean {
  return a.id === b.id && a.list_id === b.list_id;
}

/**
 * {@link SilentBatchReads} over what the checker renders with: the refs it keeps
 * current (every open dialog frame, not only the top one: an editor under a
 * write's wait is still open), and the lanes of its task lists.
 */
export function silentBatchReads(
  tasksNow: { readonly current: readonly Task[] },
  dialogNow: { readonly current: readonly DialogMode[] },
  laneOf: (task: Task) => string,
): SilentBatchReads {
  return {
    laneOf,
    current: (task) => tasksNow.current.find((now) => sameTask(now, task)) ?? null,
    isOpen: (task) =>
      dialogNow.current.some((frame) => {
        const open = taskOpenIn(frame);
        return open != null && sameTask(open, task);
      }),
  };
}

/**
 * Write a silent batch: `change` applied to the store's copy of each target,
 * one after the other (`writeAll`): a failure lets the other tasks go, a busy
 * provider holds back the rest of its account. A task that is gone, moved,
 * open in a dialog, or no longer as the batch planned it (`standsAsPlanned`)
 * is left alone. What was written comes back (the planned copies), and the
 * failure, if any.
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
      const now = reads.current(task);
      if (now == null || reads.isOpen(task) || !standsAsPlanned(now, task)) {
        left.add(task);
        return Promise.resolve();
      }
      return invoke<Task>('update_task', { task: change(now) });
    },
    { laneOf: reads.laneOf },
  );
  return { written: landed.filter((task) => !left.has(task)), failure };
}
