// What you do with tasks. The core asks what there is to ask, writes, and says what
// became of it (`host_core::task_actions`); a frontend shows its questions and tells you.

import { acting, type Became, UNASKED } from './acting';
import { notePersonFound } from './currentUserMemo';
import type { FamilyMove } from './generated/FamilyMove';
import type { FamilyTarget } from './generated/FamilyTarget';
import type { NewTask } from './generated/NewTask';
import type { Said } from './generated/Said';
import type { SavedBy } from './generated/SavedBy';
import type { Stands } from './generated/Stands';
import type { TaskChange } from './generated/TaskChange';
import type { TaskDone } from './generated/TaskDone';
import type { TaskEdit } from './generated/TaskEdit';
import type { TaskToCopy } from './generated/TaskToCopy';
import type { TaskToCreate } from './generated/TaskToCreate';
import { noteUsed } from './homes';
import { hostCall } from './hostCall';
import type { Asker, Step } from './steps';
import { todayIsoKey } from './taskDay';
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
  TaskEdit,
  TaskToCopy,
  TaskToCreate,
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

/** The save of an editor, without what the core adds itself. */
type Edit = Omit<TaskEdit, 'today'>;
type Creation = Omit<TaskToCreate, 'today'>;

/** Each of them says what became of it and never rejects; `null` where a question was left
 *  without an answer, so nothing happened. */
export interface TaskActions {
  /** Give a task a status, or press its check box where none is named. */
  press(task: Task, status?: TaskStatus, by?: SavedBy): Promise<TaskTold>;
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
  save(edit: Edit, asker: Asker): Promise<TaskTold | null>;
  create(task: Creation, asker: Asker): Promise<TaskTold | null>;
  /** A task of a title alone, on `day` or in the backlog: nothing is asked. */
  add(listId: string, title: string, day: string | null): Promise<TaskTold | null>;
}

/** What you do with tasks, said in `language`. */
export function taskActions(t: Translate, language: string): TaskActions {
  const { done: did, asked: ask } = acting(t, language);
  const told = ({ said, stands, answer }: Became<TaskDone>): TaskTold => {
    if (answer) notePersonFound(answer);
    return { said, stands, task: answer?.task ?? null, toCreate: answer?.to_create ?? [] };
  };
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
  const create = async (task: Creation, asker: Asker) => {
    const made = await asked(
      (said) =>
        hostCall('create_task_with_subtasks', { new: { ...task, today: todayIsoKey() }, said }),
      asker,
    );
    // A subtask goes where its task is: nobody chose that list.
    const isChosen = task.task.parent_id == null;
    if (made !== null && made.stands !== 'nothing' && isChosen) noteUsed('tasks', task.list_id);
    return made;
  };
  return {
    press: (task, status, by) =>
      done(hostCall('change_task_status', { change: { task, status, by, today: todayIsoKey() } })),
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
    create,
    add: (listId, title, day) => {
      const plain: Creation['task'] = { title, status: 'open', priority: 'medium', reminders: [] };
      return create({ list_id: listId, task: { ...plain, scheduled_date: day } }, UNASKED);
    },
    save: (edit, asker) =>
      asked(
        (said) => hostCall('save_task', { edit: { ...edit, today: todayIsoKey() }, said }),
        asker,
      ),
  };
}
