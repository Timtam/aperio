// A task changes its status with its family's: what is above it and below it
// follows, wherever it is pressed, and so do the tasks above a subtask that
// came or went. Each is one request to the core (`host_core::task_status`);
// what is said about it is here.

import { writeErrorMessage } from './errors';
import {
  failureOfWrites,
  familyNotAllSentence,
  writeStatusLanded,
} from './eventWriteError';
import type { StatusChanged } from './generated/StatusChanged';
import type { SubtaskCreated } from './generated/SubtaskCreated';
import type { TaskDeleted } from './generated/TaskDeleted';
import { joinSentences } from './listWords';
import type { waitingWords } from './taskSave';
import type { SavedBy, Task, TaskStatus } from './types';

export type { StatusChanged } from './generated/StatusChanged';
export type { StatusesWritten } from './generated/StatusesWritten';
export type { SubtaskCreated } from './generated/SubtaskCreated';
export type { TaskDeleted } from './generated/TaskDeleted';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** A task whose status changes. */
export interface StatusChange {
  /** As the surface showed it. */
  task: Task;
  /** Without one: where a press on its check box leads. */
  status?: TaskStatus;
  /** The day it is for whoever pressed. */
  today: string;
  by?: SavedBy;
}

/** A subtask to create. It takes the rest from its parent. */
export interface SubtaskToCreate {
  parent: Task;
  title: string;
  today: string;
}

/** A task to delete. */
export interface TaskToDelete {
  /** As the surface showed it. */
  task: Task;
  today: string;
}

/** What became of a press on a status. */
export interface StatusPress {
  /** What the task was to become; unknown where the press failed altogether. */
  status: TaskStatus | null;
  /** The task has that status, or its change waits. */
  stands: boolean;
  /** Something did not come through, of the task itself or of its family. */
  failed: boolean;
  /** What to say about it. A surface reads its rows again first, as this may
   *  have to ask what waits. */
  sentence: () => Promise<string>;
}

/** The sentences of a surface about its status changes, over its own
 *  {@link waitingWords}. */
export function statusWords({
  withWaiting,
  deletedOrWaiting,
}: Pick<ReturnType<typeof waitingWords>, 'withWaiting' | 'deletedOrWaiting'>) {
  /** `sentence`, and that a task above or below did not follow. */
  const andFamily = (sentence: string, failures: readonly unknown[], t: Translate): string =>
    joinSentences(sentence, familyNotAllSentence(failures, t));

  return {
    /** What became of `change`, a press on the task `title`; `done` says that
     *  the task itself has its new status. Never rejects. */
    async statusPressed(
      change: Promise<StatusChanged>,
      title: string,
      done: (status: TaskStatus) => string,
      t: Translate,
    ): Promise<StatusPress> {
      const failedWith = (err: unknown) =>
        t('views.tasks.statusChangeFailed', { title, message: writeErrorMessage(err, t) });
      let changed: StatusChanged;
      try {
        changed = await change;
      } catch (err) {
        return {
          status: null,
          stands: false,
          failed: true,
          sentence: async () => failedWith(err),
        };
      }
      const { status, others, written } = changed;
      const { saved, own_failure: own, failures } = written;
      const stands = own == null || writeStatusLanded(own);
      const said = () => {
        if (own != null && stands) return andFamily(writeErrorMessage(own, t), failures, t);
        if (own != null) {
          return failedWith(failureOfWrites('cascade', [own, ...failures], saved.length > 0));
        }
        if (failures.length > 0) {
          const counts = t('views.tasks.cascadePartial', {
            count: failures.length,
            applied: others - failures.length,
            total: others,
            failed: failures.length,
          });
          const why = writeErrorMessage(failureOfWrites('cascade', failures, true), t);
          return `${done(status)} ${counts} ${why}`;
        }
        if (others === 0) return done(status);
        return `${done(status)} ${t('views.tasks.cascadeSuffix', { count: others })}`;
      };
      return {
        status,
        stands,
        failed: own != null || failures.length > 0,
        sentence: () => withWaiting(said(), saved, t, { many: others > 0 }),
      };
    },

    /** That a subtask stands, or waits to, and what is above it with it. */
    subtaskAdded({ task, above }: SubtaskCreated, t: Translate): Promise<string> {
      const added = t('dialogs.task.subtasks.added', { title: task.title });
      return withWaiting(andFamily(added, above.failures, t), [task, ...above.saved], t);
    },

    /** That a task is gone, in the surface's own `sentence`, or waits to be, and
     *  what became of the tasks above it. */
    async taskDeleted(
      { waits, above }: TaskDeleted,
      sentence: string,
      t: Translate,
    ): Promise<string> {
      const gone = await deletedOrWaiting(sentence, waits, t);
      return withWaiting(andFamily(gone, above.failures, t), above.saved, t, { many: true });
    },
  };
}
