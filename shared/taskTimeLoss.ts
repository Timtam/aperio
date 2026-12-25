type Translate = (key: string, values?: Record<string, unknown>) => string;

/** The parts of a task that carry its time of day. */
export interface TimedTask {
  scheduled_date?: string | null;
  scheduled_time?: string | null;
  deadline_date?: string | null;
  deadline_time?: string | null;
}

/** How many times of day a task has: its planned time and its deadline
 *  time, each counting only with its date, as the save sends them. */
export function timesOfDay(task: TimedTask): number {
  return (
    (task.scheduled_date && task.scheduled_time ? 1 : 0) +
    (task.deadline_date && task.deadline_time ? 1 : 0)
  );
}

/** Whether a task has a time of day at all. */
export function hasTimeOfDay(task: TimedTask): boolean {
  return timesOfDay(task) > 0;
}

/** How the task reaches the list: the editor saves it there, the move and
 *  copy gestures (menu, dialog, drag) move or copy it. */
export type TimeLossAction = 'save' | 'move' | 'copy';

const TITLE: Record<TimeLossAction, string> = {
  save: 'dialogs.task.timeLoss.titleSave',
  move: 'dialogs.task.timeLoss.titleMove',
  copy: 'dialogs.task.timeLoss.titleCopy',
};
const YES: Record<TimeLossAction, string> = {
  save: 'dialogs.task.timeLoss.yesSave',
  move: 'dialogs.task.timeLoss.yesMove',
  copy: 'dialogs.task.timeLoss.yesCopy',
};

/**
 * The question before a task with a time reaches a list that keeps whole
 * days only (Google Tasks, Exchange), or `null` where nothing is lost: the
 * server would drop the time without an error (Toni, 2026-11-30: "Uhrzeit
 * der Aufgabe"). Every way there asks — the editor's save, and moving or
 * copying it by menu, dialog or drag (review round 3, Toni: "gleich mit ins
 * Paket"). `storable` is the list's own answer (`canSetTaskTime`); `task`
 * is the task as it would be written; `moved` are the subtasks that go
 * along (a list change, a copy), whose times are lost the same way. The
 * answer yes writes all of them without times.
 */
export function taskTimeLossQuestion(
  input: {
    storable: boolean;
    listName: string;
    task: TimedTask;
    moved?: readonly TimedTask[];
    action?: TimeLossAction;
  },
  t: Translate,
): { title: string; message: string; confirm: string } | null {
  if (input.storable) return null;
  const ownTimes = timesOfDay(input.task);
  const own = ownTimes > 0;
  const timedSubtasks = (input.moved ?? []).filter(hasTimeOfDay);
  const subtasks = timedSubtasks.length;
  if (!own && subtasks === 0) return null;
  const action = input.action ?? 'save';
  const list = input.listName;
  const subtaskTimes = timedSubtasks.reduce((sum, task) => sum + timesOfDay(task), 0);
  const reason =
    subtasks === 0
      ? t('dialogs.task.timeLoss.lost', { list, count: ownTimes })
      : !own && subtasks === 1 && subtaskTimes > 1
        ? // One subtask with a planned and a deadline time (review round 6).
          t('dialogs.task.timeLoss.lostOneSubtaskTimes', { list })
        : t(own ? 'dialogs.task.timeLoss.lostBoth' : 'dialogs.task.timeLoss.lostSubtasks', {
            list,
            count: subtasks,
          });
  // "Ohne Uhrzeiten …" / "without times" where more than one is lost: a
  // planned time and a deadline time are two (review round 5).
  const times = ownTimes + subtaskTimes;
  const title = t(TITLE[action], { count: times });
  return { title, message: `${reason} ${title}`, confirm: t(YES[action], { count: times }) };
}

/** {@link taskTimeLossQuestion} about a task that takes its subtasks along:
 *  they are read only where the list keeps whole days. */
export async function familyTimeLossQuestion(
  input: Omit<Parameters<typeof taskTimeLossQuestion>[0], 'moved'>,
  family: () => Promise<readonly TimedTask[]>,
  t: Translate,
): Promise<ReturnType<typeof taskTimeLossQuestion>> {
  if (input.storable) return null;
  return taskTimeLossQuestion({ ...input, moved: await family() }, t);
}
