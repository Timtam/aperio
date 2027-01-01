// What you do with tasks. The core asks what there is to ask, writes, and says what
// became of it (`host_core::task_actions`); a frontend shows its questions and tells you.

import { acting, type Became, UNASKED } from './acting';
import type { FamilyMove } from './generated/FamilyMove';
import type { FamilyTarget } from './generated/FamilyTarget';
import type { NewTask } from './generated/NewTask';
import type { Said } from './generated/Said';
import type { Asked } from './generated/Asked';
import type { Stands } from './generated/Stands';
import type { TaskChange } from './generated/TaskChange';
import type { TaskDone } from './generated/TaskDone';
import type { TaskToAdd } from './generated/TaskToAdd';
import type { TaskToCopy } from './generated/TaskToCopy';
import type { TaskToSave } from './generated/TaskToSave';
import { noteUsed } from './homes';
import { hostCall } from './hostCall';
import type { Asker, Step } from './steps';
import { todayIsoKey } from './dateKey';
import type { Task, TaskStatus } from './types';

export type { StatusChange } from './generated/StatusChange';
export type { SubtaskToCreate } from './generated/SubtaskToCreate';
export type { TaskToDelete } from './generated/TaskToDelete';
export type {
  FamilyMove,
  FamilyTarget,
  NewTask,
  TaskChange,
  TaskDone,
  TaskToCopy,
};

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** What became of something you did with a task, in words. */
export interface TaskTold {
  /** Empty where there is nothing to say. */
  said: string;
  /** `nothing`: a form stays open to try again. `partly`: doing it again might make it
   *  twice, so a form only says it and closes. */
  stands: Stands;
  /** The task as it stands now. */
  task: Task | null;
  /** The titles of new subtasks still to be created: an editor goes on with them. */
  toCreate: string[];
}

/** What an editor saves, without what is added here. */
type Save = Omit<TaskToSave, 'today'>;

/** Each of them says what became of it and never rejects; `null` where a question was left
 *  without an answer, so nothing happened. */
export interface TaskActions {
  /** Give a task a status, or press its check box where none is named. `asked` by somebody
   *  who may ask once more: under the same id it counts once. */
  press(task: Task, status?: TaskStatus, asked?: Asked): Promise<TaskTold>;
  /** Plan it, send it to the backlog, or give it another priority. */
  change(task: Task, change: TaskChange): Promise<TaskTold>;
  addSubtask(parent: Task, title: string): Promise<TaskTold>;
  remove(task: Task, asker: Asker): Promise<TaskTold | null>;
  /** To another list with its subtasks, or another section of its own. */
  move(family: FamilyMove, asker: Asker): Promise<TaskTold | null>;
  /** Into a list with its subtasks, or beside itself on its own. */
  copy(copy: TaskToCopy, asker: Asker): Promise<TaskTold | null>;
  /** A copy beside itself, on its own: nothing is asked. */
  duplicate(task: Task): Promise<TaskTold | null>;
  /** What an editor has: a change of its task, or a new one. */
  save(save: Save, asker: Asker): Promise<TaskTold | null>;
  /** A task of a title alone, on `day` or in the backlog: nothing is asked. */
  add(listId: string, title: string, day: string | null): Promise<TaskTold | null>;
}

/** What you do with tasks, said in `language`. */
export function taskActions(t: Translate, language: string): TaskActions {
  const { done: did, asked: ask } = acting(t, language);
  const told = ({ said, stands, answer }: Became<TaskDone>): TaskTold => ({
    said,
    stands,
    task: answer?.task ?? null,
    toCreate: answer?.to_create ?? [],
  });
  const done = async (writing: Promise<TaskDone>): Promise<TaskTold> => told(await did(writing));
  const asked = async (
    start: (said: Said) => Promise<Step<TaskDone>>,
    asker: Asker,
  ): Promise<TaskTold | null> => {
    const became = await ask(start, asker);
    return became && told(became);
  };
  const copy = (copy: TaskToCopy, asker: Asker) =>
    asked((said) => hostCall('copy_task', { copy, said }), asker);
  /** A list you had something made in is the one last used. */
  const madeIn = (list_id: string, made: TaskTold | null): TaskTold | null => {
    if (made !== null && made.stands !== 'nothing') noteUsed('tasks', list_id);
    return made;
  };
  return {
    press: (task, status, asked) =>
      done(
        hostCall('change_task_status', {
          change: { task, status, today: todayIsoKey(), ...asked },
        }),
      ),
    change: (task, change) =>
      done(hostCall('change_task', { change: { task, ...change, today: todayIsoKey() } })),
    addSubtask: (parent, title) =>
      done(hostCall('create_subtask', { subtask: { parent, title, today: todayIsoKey() } })),
    remove: (task, asker) =>
      asked(
        (said) => hostCall('delete_task', { deletion: { task, today: todayIsoKey() }, said }),
        asker,
      ),
    move: (family, asker) => asked((said) => hostCall('move_family', { family, said }), asker),
    copy,
    duplicate: (task) => copy({ task }, UNASKED),
    add: async (list_id, title, day) => {
      const plain: TaskToAdd = { list_id, title, day, today: todayIsoKey() };
      return madeIn(list_id, await asked((said) => hostCall('add_task', { new: plain, said }), UNASKED));
    },
    save: async (save, asker) => {
      const { form, task } = save;
      const saved = await asked(
        (said) => hostCall('save_task', { save: { ...save, today: todayIsoKey() }, said }),
        asker,
      );
      // A subtask goes where its task is: nobody chose that list.
      return task === null && form.parent_id === null ? madeIn(form.list_id, saved) : saved;
    },
  };
}
