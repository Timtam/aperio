type Translate = (key: string, values?: Record<string, unknown>) => string;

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
 *  "Ohne Uhrzeit …": none rather than left for the server to drop, so the
 *  store and the caches agree. */
export const WITHOUT_TIMES = {
  scheduled_time: null,
  scheduled_end_time: null,
  deadline_time: null,
} as const;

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
 * answer yes writes all of them without times (`WITHOUT_TIMES`).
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
  const own = hasTimeOfDay(input.task);
  const subtasks = (input.moved ?? []).filter(hasTimeOfDay).length;
  if (!own && subtasks === 0) return null;
  const action = input.action ?? 'save';
  const list = input.listName;
  const reason =
    subtasks === 0
      ? t('dialogs.task.timeLoss.lost', { list })
      : t(own ? 'dialogs.task.timeLoss.lostBoth' : 'dialogs.task.timeLoss.lostSubtasks', {
          list,
          count: subtasks,
        });
  // "Ohne Uhrzeiten …" / "without times" where more than one is lost.
  const times = (own ? 1 : 0) + subtasks;
  const title = t(TITLE[action], { count: times });
  return { title, message: `${reason} ${title}`, confirm: t(YES[action], { count: times }) };
}
