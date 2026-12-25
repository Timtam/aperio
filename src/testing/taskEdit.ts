// What the core answers to a saved task editor, for tests of the surfaces that
// ask for it.

import type { SubtasksStopped, TaskEdit, TaskSaved, TaskToCreate } from '@aperio/shared';
import type { Task } from '../api/types';
import { written } from './taskStatus';

/** The save a `save_task` call asked for. */
export const editAsked = (payload: unknown) => (payload as { edit: TaskEdit }).edit;

/** The task a `create_task_with_subtasks` call asked for. */
export const creationAsked = (payload: unknown) => (payload as { new: TaskToCreate }).new;

/** `task` stands, and `more` is what else became of its save. */
export const taskStands = (task: Task, more: Partial<TaskSaved> = {}): TaskSaved => ({
  there: { rows: [{ from: task.id, task }], stopped: null },
  own_failure: null,
  others: 0,
  followed: written(),
  subtasks: [],
  subtasks_stopped: null,
  ...more,
});

/** The task saved as it was asked for, and `more` is what else became of it. */
export const editSaved = (payload: unknown, more: Partial<TaskSaved> = {}): TaskSaved =>
  taskStands(editAsked(payload).edited, more);

/** New subtasks stopped by `failure`, with `missing` not created. */
export const subtasksStopped = (
  failure: SubtasksStopped['failure'],
  ...missing: string[]
): Pick<TaskSaved, 'subtasks_stopped'> => ({ subtasks_stopped: { failure, missing } });
