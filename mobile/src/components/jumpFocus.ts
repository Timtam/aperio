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
 * show the target day yet, or its rows are still loading; `focus` once the
 * row is mounted; `giveUp` when the day has settled without it (the sentence
 * is said alone); `drop` when the host never got there.
 */
export function jumpStep({
  dayKeys,
  targetDay,
  rowMounted,
  settled,
  ageMs,
}: {
  dayKeys: readonly string[];
  targetDay: string;
  rowMounted: boolean;
  settled: boolean;
  ageMs: number;
}): JumpStep {
  if (!dayKeys.includes(targetDay)) return ageMs > JUMP_GIVE_UP_MS ? 'drop' : 'wait';
  if (rowMounted) return 'focus';
  return settled ? 'giveUp' : 'wait';
}
