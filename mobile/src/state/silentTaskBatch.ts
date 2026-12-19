import { errorMessageText, standsAsPlanned, writeAll } from '@aperio/shared';
import type { Task } from '@aperio/shared';

/**
 * What a silent day-start batch (the carry-over, the deadline pin) reads and
 * writes through, one task after the other. The batch can go out long after
 * it planned, so each write asks again first, as on the desktop
 * (`src/components/silentTaskBatch.ts`).
 */
export interface SilentBatchDeps {
  /** A busy provider holds back the rest of its account (`writeAll`). */
  laneOf: (task: Task) => string;
  /** A fresh read of the task, or `null` once it is gone. */
  current: (task: Task) => Promise<Task | null>;
  /** Whether a screen has the task open: its save would undo the batch's
   *  write, or be undone by it. */
  isOpen: (task: Task) => boolean;
  write: (task: Task) => Promise<unknown>;
  log: (level: 'info' | 'warn', line: string) => void;
}

/**
 * Write a silent batch as the desktop does (`writeAll`): `change` applied to
 * a fresh read of each target, one task after the other; a failure is logged
 * and lets the other tasks go, a busy provider holds back the rest of its
 * account. A task that is gone, in another list, open on a screen (asked
 * after the read, right before the write, as on the desktop), or no longer as
 * the batch planned it (`standsAsPlanned`) is left alone. What was written
 * comes back (the planned copies), and the failure, if any.
 */
export async function writeSilentBatch(
  what: string,
  targets: readonly Task[],
  change: (task: Task) => Task,
  deps: SilentBatchDeps,
): Promise<{ written: Task[]; failure: unknown }> {
  const left = new Set<Task>();
  const { landed, failure } = await writeAll(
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
        return;
      }
      await deps.write(change(now));
    },
    { laneOf: deps.laneOf },
  );
  const written = landed.filter((task) => !left.has(task));
  if (failure !== null) {
    deps.log(
      'warn',
      `day-start: ${what} wrote ${written.length} of ${targets.length}: ${errorMessageText(failure)}`,
    );
  }
  if (left.size > 0) {
    deps.log('info', `day-start: ${what} left ${left.size} task(s) alone (open or changed)`);
  }
  return { written, failure };
}
