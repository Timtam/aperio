// What a task's editor saves, on the desktop and on the phone: the task, the
// subtasks it takes along into another list, the statuses its own brings with
// it, and the subtasks staged in the form. It is one request to the core
// (`host_core::task_edit`); what is said about it, and whether the editor
// closes, is here.

import { withLaterForBusy, writeErrorMessage } from './errors';
import {
  eventWriteFailureReason,
  eventWriteLeftover,
  familyNotAllSentence,
  partlySavedCauseReason,
  writeNeverLanded,
} from './eventWriteError';
import type { SubtasksStopped } from './generated/SubtasksStopped';
import type { TaskSaved } from './generated/TaskSaved';
import { joinNames } from './listWords';
import { familyMovedSentence, tasksThere } from './taskFamily';
import type { waitingWords } from './taskSave';
import type { Task } from './types';

export type { SubtasksStopped } from './generated/SubtasksStopped';
export type { TaskSaved } from './generated/TaskSaved';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** A task that stands, as its editor saves it. */
export interface TaskEdit {
  /** As the editor opened it. */
  task: Task;
  /** What it becomes. In another list it goes there with its subtasks. */
  edited: Task;
  /** Somebody chose its status here. Otherwise it keeps the one it has by now. */
  status_chosen: boolean;
  /** Its subtasks go without times, as the person answered "Ohne Uhrzeit …". */
  without_times: boolean;
  /** Titles of the subtasks to create under it. */
  subtasks: readonly string[];
  /** The day it is for whoever saves. */
  today: string;
}

/** What a new task starts with. */
export interface NewTask {
  title: string;
  description: string | null;
  status: Task['status'];
  priority: Task['priority'];
  effort: Task['effort'];
  scheduled_date: string | null;
  scheduled_time: string | null;
  /** End of the planned block; needs `scheduled_time`. Most new tasks plan none. */
  scheduled_end_time?: string | null;
  deadline_date: string | null;
  deadline_time: string | null;
  deadline_reminder_days: Task['deadline_reminder_days'];
  recurrence: unknown;
  parent_id: string | null;
  section_id: string | null;
  color_label: string | null;
  reminders: Task['reminders'];
  assignees: Task['assignees'];
  sound: Task['sound'];
}

/** A new task, as an editor saves it. */
export interface TaskToCreate {
  list_id: string;
  task: NewTask;
  subtasks: readonly string[];
  today: string;
}

/** What an editor does once its save is through, and says about it. A surface
 *  reads its rows again before it asks for the `sentence`, as that may have to
 *  ask what waits. */
export type EditorSaved = { sentence: () => Promise<string> } & (
  | {
      /** `done`: it closes. `notice`: it closes too, but something did not come
       *  through, and saving again would not help. `failed`: nothing was saved,
       *  and it stays open. */
      kind: 'done' | 'notice' | 'failed';
    }
  | {
      /** The task stands without all of its new subtasks: the editor goes on
       *  as the one of `task`, with the titles still to create. */
      kind: 'again';
      task: Task;
      subtasks: string[];
    }
);

/** The sentences of a surface about what its task editor saved, over its own
 *  {@link waitingWords}. */
export function editorWords({ withWaiting }: Pick<ReturnType<typeof waitingWords>, 'withWaiting'>) {
  return {
    /**
     * What became of `saving`, a save with these new `subtasks`. `done` is said
     * where all of it came through. Never rejects.
     */
    async editorSaved(
      saving: Promise<TaskSaved>,
      {
        done,
        subtasks,
        containerName,
      }: {
        done: string;
        subtasks: readonly string[];
        containerName: (id: string) => string | undefined;
      },
      t: Translate,
    ): Promise<EditorSaved> {
      const notCreated =
        subtasks.length > 0
          ? t('dialogs.task.subtasks.draftsNotCreated', {
              count: subtasks.length,
              titles: quoted(subtasks, t),
            })
          : null;
      let saved: TaskSaved;
      try {
        saved = await saving;
      } catch (err) {
        const failure = writeErrorMessage(err, t);
        // Something of it stands: saving again would write that twice.
        return eventWriteLeftover(err) != null
          ? { kind: 'notice', sentence: async () => sentences(failure, notCreated) }
          : { kind: 'failed', sentence: async () => failure };
      }
      const { there, own_failure: own, others, followed, subtasks_stopped: stopped } = saved;
      const rows = tasksThere(there);
      const all = [...rows, ...followed.saved, ...saved.subtasks];
      // Said of the task and of others: how many of them wait, not that "it" does.
      const waiting = (text: string) => withWaiting(text, all, t, { many: true });

      const moved = familyMovedSentence(there, containerName, t, { statusLeft: others > 0 });
      const family = familyNotAllSentence(followed.failures, t);
      if (own != null || there.stopped != null) {
        const text = own != null ? sentences(writeErrorMessage(own, t), family) : (moved ?? '');
        return { kind: 'notice', sentence: async () => sentences(await waiting(text), notCreated) };
      }
      if (stopped != null) {
        const [task] = rows;
        const { text, left } = newSubtasksStopped(task.title, stopped, t);
        const sentence = () => waiting(sentences(moved, text, family));
        return left.length > 0
          ? { kind: 'again', task, subtasks: left, sentence }
          : { kind: 'notice', sentence };
      }
      if (moved || family) {
        return { kind: 'notice', sentence: () => waiting(sentences(moved ?? done, family)) };
      }
      return { kind: 'done', sentence: () => withWaiting(done, all, t) };
    },
  };
}

/** Why the new subtasks of the task `title` stopped, and which of them are
 *  `left` to create: one that stands in part, or may stand, is not. */
function newSubtasksStopped(
  title: string,
  { failure, missing }: SubtasksStopped,
  t: Translate,
): { text: string; left: string[] } {
  const partly = eventWriteLeftover(failure) != null;
  const mayStand = !partly && !writeNeverLanded(failure);
  const reason = eventWriteFailureReason(failure, t);
  const left = partly || mayStand ? missing.slice(1) : missing;
  const draft = quoted(missing.slice(0, 1), t);
  if (left.length === 0) {
    const text = mayStand
      ? t('dialogs.task.subtasks.draftMayStand', { title, draft, reason })
      : writeErrorMessage(failure, t);
    return { text, left };
  }
  const values = { title, count: left.length, titles: quoted(left, t) };
  if (mayStand) {
    const text = t('dialogs.task.subtasks.draftMayStandThenRest', { ...values, draft, reason });
    return { text, left };
  }
  if (partly) {
    // A busy provider has a sentence of its own, any other cause is named.
    const why = partlySavedCauseReason(failure, t);
    const text = why
      ? t('dialogs.task.subtasks.draftPartlyWhyThenRest', { ...values, draft, reason: why })
      : t('dialogs.task.subtasks.draftPartlyThenRest', { ...values, draft });
    return { text, left };
  }
  const text = t('dialogs.task.subtasks.draftsFailed', { ...values, reason });
  return { text: withLaterForBusy(text, failure, t), left };
}

const quoted = (titles: readonly string[], t: Translate): string =>
  joinNames(
    titles.map((title) => t('actions.quotedTitle', { title })),
    t,
  );

const sentences = (...parts: (string | null)[]): string => parts.filter(Boolean).join(' ');
