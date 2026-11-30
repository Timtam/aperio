/** The parts of a task that carry its time of day. */
export interface TimedTask {
  scheduled_date?: string | null;
  scheduled_time?: string | null;
  deadline_date?: string | null;
  deadline_time?: string | null;
}

/** Whether a task has a time of day: a time counts only with its date, as
 *  the save sends it. */
export function hasTimeOfDay(task: TimedTask): boolean {
  return (
    (!!task.scheduled_date && !!task.scheduled_time) ||
    (!!task.deadline_date && !!task.deadline_time)
  );
}

/** The time fields a task is written without, once the user answered
 *  "Ohne Uhrzeit speichern": none rather than left for the server to drop,
 *  so the store and the caches agree. */
export const WITHOUT_TIMES = {
  scheduled_time: null,
  scheduled_end_time: null,
  deadline_time: null,
} as const;

/**
 * The question before saving a task with a time into a list that keeps whole
 * days only (Google Tasks, Exchange), or `null` where nothing is lost: the
 * server would drop the time without an error (Toni, 2026-11-30: "Uhrzeit der
 * Aufgabe"). `storable` is the list's own answer (`canSetTaskTime`); the slots
 * are the form's, a time counting only with its date, as the save sends it.
 * `moved` are the subtasks a list change takes along (review round 2): their
 * times are lost the same way, so they are named and asked about too.
 */
export function taskTimeLossQuestion(input: {
  storable: boolean;
  listName: string;
  scheduledDate: string;
  scheduledTime: string;
  deadlineDate: string;
  deadlineTime: string;
  moved?: readonly TimedTask[];
}): { key: string; values: Record<string, string | number> } | null {
  if (input.storable) return null;
  const own =
    (input.scheduledDate !== '' && input.scheduledTime !== '') ||
    (input.deadlineDate !== '' && input.deadlineTime !== '');
  const subtasks = (input.moved ?? []).filter(hasTimeOfDay).length;
  if (subtasks === 0) {
    return own ? { key: 'dialogs.task.timeLoss.question', values: { list: input.listName } } : null;
  }
  return {
    key: own ? 'dialogs.task.timeLoss.questionBoth' : 'dialogs.task.timeLoss.questionSubtasks',
    values: { list: input.listName, count: subtasks },
  };
}
