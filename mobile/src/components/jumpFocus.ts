// "Go to the current task" on a recurring task's preview row (TODO B14, from
// #310): the calendar moves to the day of the real row, and the screen
// reader's focus goes onto that row, so its Delete action acts on it at once.
// Pure rules, so the desktop's vitest can run them (the phone has no test
// runner of its own); CalendarDayList does the focus move and the speech.

/** The key a task row registers its node under: the task and the day it
 *  shows on, the same identity as the row's React key. */
export function jumpRowKey(taskId: string, dayKey: string): string {
  return `${taskId}@${dayKey}`;
}

/** How long a jump waits for its day before it lets go without a word: the
 *  host moves there at once, so only a jump the host never followed waits
 *  this long, and its sentence would come too late to belong to it. */
export const JUMP_GIVE_UP_MS = 10_000;

export type JumpStep = 'wait' | 'focus' | 'giveUp' | 'drop';

/**
 * What a pending jump does on this render. `wait` while the list does not
 * show the target day yet, or the window's rows are not in yet (the row may
 * already be mounted: tasks stay across windows, but the events that arrive
 * would push it down after it was scrolled into view, review round 1);
 * `focus` once the day has settled with the row; `giveUp` when it settled
 * without it (the sentence is said alone); `drop` when the host never got
 * there, or left the day again before the jump landed (`arrived`: the list
 * showed it once; the user paged on, review round 2). A day that does not
 * settle within the give-up time is taken as it stands; the list runs the
 * step once more at that time, so it never waits on a later change.
 */
export function jumpStep({
  dayKeys,
  targetDay,
  rowMounted,
  settled,
  ageMs,
  arrived = false,
}: {
  dayKeys: readonly string[];
  targetDay: string;
  rowMounted: boolean;
  settled: boolean;
  ageMs: number;
  arrived?: boolean;
}): JumpStep {
  if (!dayKeys.includes(targetDay)) {
    return arrived || ageMs > JUMP_GIVE_UP_MS ? 'drop' : 'wait';
  }
  if (!settled && ageMs <= JUMP_GIVE_UP_MS) return 'wait';
  return rowMounted ? 'focus' : 'giveUp';
}
