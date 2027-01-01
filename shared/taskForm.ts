// A task while it is written in an editor (`cal_core::task_form`). A plain field an editor
// sets itself; what takes others along it asks for here.

import { coreRule } from './core';
import { typedDayKey } from './dateKey';
import type {
  RemindersOf,
  Task,
  TaskForm,
  TaskFormChange,
  TaskFormFilled,
  TaskFormShown,
  TaskList,
} from './types';

const takesOf = (lists: readonly TaskList[], id: string) =>
  lists.find((list) => list.id === id)?.task_capabilities ?? null;

export const taskFormOf = (task: Task): TaskForm => coreRule('task_form', { opens: 'task', task });

/** A new one, in `list_id` or nowhere yet (`''`). */
export const newTaskForm = (
  list_id: string,
  start: { title?: string; day?: string | null; parent_id?: string | null } = {},
): TaskForm =>
  coreRule('task_form', {
    opens: 'new',
    list_id,
    title: start.title ?? '',
    day: typedDayKey(start.day ?? ''),
    parent_id: start.parent_id ?? null,
  });

export const taskFormWith = (form: TaskForm, change: TaskFormChange): TaskForm =>
  coreRule('task_form_with', form, change);

/** How often it repeats. What the list of the form does not keep of that goes. */
export const taskFormRepeating = (
  form: TaskForm,
  to: TaskForm['repeat']['frequency'],
  lists: readonly TaskList[],
): TaskForm => taskFormWith(form, { set: 'frequency', to, takes: takesOf(lists, form.list_id) });

/** Filled from an earlier task. It `stays` in its list where you put it there. */
export const taskFormFilled = (
  form: TaskForm,
  earlier: Task,
  stays: boolean,
  lists: readonly TaskList[],
): TaskFormFilled =>
  coreRule(
    'task_form_filled',
    form,
    earlier,
    stays,
    lists.map(({ id, name, read_only }) => ({ id, name, read_only })),
  );

/** Whether something would be lost with it: what is not as it was `opened`, or `subtasks` it is
 *  still to make. */
export const taskFormChanged = (form: TaskForm, opened: TaskForm, subtasks: string[]): boolean =>
  coreRule('task_form_changed', form, opened, subtasks);

/** What an editor shows of it. `task` is the one it was opened with. */
export const taskFormShown = (
  form: TaskForm,
  task: Task | null,
  lists: readonly TaskList[],
): TaskFormShown =>
  coreRule('task_form_shown', form, {
    takes: takesOf(lists, form.list_id),
    stored: task && { completed_at: task.completed_at, takes: takesOf(lists, task.list_id) },
  });

/** Whose its reminders are: what the list does not keep of them, Aperio keeps itself. */
export const taskFormReminding = (form: TaskForm, lists: readonly TaskList[]): RemindersOf => {
  const keeps = takesOf(lists, form.list_id)?.reminders;
  return keeps ? { of: 'task', keeps } : { of: 'task' };
};

/** The whole number a field holds, once it is one between `least` and `most`. */
export const numberTyped = (text: string, least: number, most: number): number | null =>
  coreRule('number_typed', text, least, most);
