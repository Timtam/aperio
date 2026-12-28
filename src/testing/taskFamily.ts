// What the core answers to a task moved or copied with its family, for tests of
// the surfaces that ask for it.

import type { FamilyMove, FamilyTarget, FamilyThere, TaskToCopy, WriteError } from '@aperio/shared';
import type { Task } from '../api/types';

/** The move a `move_family` call asked for. */
export const moveAsked = (payload: unknown) => (payload as { family: FamilyMove }).family;

/** The copy a `copy_task` call asked for. */
export const copyAsked = (payload: unknown) => (payload as { copy: TaskToCopy }).copy;

const inside = (task: Task, target: FamilyTarget): Task => ({
  ...task,
  list_id: target.list_id,
  section_id: target.section_id ?? null,
});

/** All of it moved as it was asked for, with `below` as the subtasks. */
export function familyMoved(payload: unknown, below: readonly Task[] = []): FamilyThere {
  const { task, target, edited } = moveAsked(payload);
  const rows = [edited ?? inside(task, target), ...below.map((row) => inside(row, target))];
  return { rows: rows.map((row) => ({ from: row.id, task: row })), stopped: null };
}

/** `there`, stopped by `failure` before `missing` went, with `more` on the task. */
export function familyStopped(
  { rows }: FamilyThere,
  failure: WriteError,
  missing: string[],
  more: Partial<Task> = {},
): FamilyThere {
  const [root, ...below] = rows;
  return {
    rows: [{ from: root.from, task: { ...root.task, ...more } }, ...below],
    stopped: { failure, missing, deeper: false },
  };
}

/** The task copied as it was asked for, under `id`. */
export function taskCopied(payload: unknown, id = 'copy'): FamilyThere {
  const { task, target } = copyAsked(payload);
  const copy = target ? inside(task, target) : task;
  return { rows: [{ from: task.id, task: { ...copy, id } }], stopped: null };
}
