// A task goes to another list with its whole family (E13 of
// `DESIGN-write-operations.md`): its subtasks, theirs, and so on. Moved or
// copied, dragged or saved in the editor, on the desktop and on the phone, it
// is this one way.

import { assigneesAfterMove } from './assigneePool';
import { writeAfterLanded } from './eventWriteError';
import { stoppedFamily, withMovedRows } from './movedOriginals';
import { idNow } from './ownNames';
import { isLeaving, type TaskSave } from './taskSave';
import { WITHOUT_TIMES } from './taskTimeLoss';
import type { Task } from './types';

/** Every subtask of `taskId` in `all`, however deep, each after its parent. Not
 *  one on its way out, nor what is below it: taken along it would stay. */
export function descendantsOf(taskId: string, all: readonly Task[]): Task[] {
  const out: Task[] = [];
  const root = idNow(taskId, all);
  const stack: string[] = [root];
  // Every task once at most: a provider may deliver a circle of parents.
  const seen = new Set<string>([root]);
  for (let id = stack.pop(); id != null; id = stack.pop()) {
    for (const task of all) {
      if (task.parent_id === id && !seen.has(task.id) && !isLeaving(task)) {
        seen.add(task.id);
        out.push(task);
        stack.push(task.id);
      }
    }
  }
  return out;
}

/** Where a family goes. */
export interface FamilyTarget {
  listId: string;
  /** Where inside the list all of it lands, or `null` for no section. The
   *  section a task has now means something only in the list it leaves, so
   *  whoever has none in mind says so. */
  sectionId: string | null;
  /** Written without times, as the person answered "Ohne Uhrzeit …" for a list
   *  that keeps whole days (`taskTimeLossQuestion`). */
  withoutTimes?: boolean;
}

/** How far a move came: the rows that came back, the task first, and the
 *  subtasks still to go. */
export interface FamilyMove {
  moved: Task[];
  left: Task[];
}

/** `task` as it stands in the target. */
function inTarget(task: Task, { listId, sectionId, withoutTimes }: FamilyTarget): Task {
  return {
    ...task,
    list_id: listId,
    section_id: sectionId,
    // The people of the list it leaves are not the target's.
    assignees: assigneesAfterMove(task, listId),
    ...(withoutTimes ? WITHOUT_TIMES : {}),
  };
}

/**
 * Have the subtasks `family` ({@link descendantsOf}) of the task `rootId`
 * follow it to `target`. It moved already, and its row is the first of
 * `going.moved`; what follows is noted there, for what a move says that stops
 * part way.
 *
 * A move to or from a provider gives each copy a new id: every subtask goes
 * under its parent's new one. The rows by the ids the tasks had before.
 */
export async function moveDescendants(
  rootId: string,
  family: readonly Task[],
  target: FamilyTarget,
  save: (task: Task, how: TaskSave) => Promise<Task>,
  going: FamilyMove,
): Promise<Map<string, Task>> {
  const rows = new Map<string, Task>();
  const root = going.moved[0].id;
  const parents = new Map([[rootId, root]]);
  going.left = [...family];
  for (const task of family) {
    const parent = task.parent_id;
    // The task itself moved: a subtask's failure never reads as "nothing was
    // changed" (decision 277).
    const row = await writeAfterLanded('subtasks', () =>
      save(
        {
          ...inTarget(task, target),
          parent_id: (parent != null && parents.get(parent)) || root,
        },
        { before: task, previousListId: task.list_id },
      ),
    );
    going.moved.push(row);
    going.left.shift();
    rows.set(task.id, row);
    parents.set(task.id, row.id);
  }
  return rows;
}

/**
 * Move `task` with its subtasks `family` ({@link descendantsOf}) to another
 * list. Each save names the list it leaves: the same store updates the row, any
 * other writes it anew there and deletes the original.
 *
 * The rows as the host returned them, the task first: one whose original a busy
 * provider kept carries `original_left_in` (decision 277), for the surface to
 * say. A move that stops at a subtask rejects with the rows that came back and
 * the subtasks that did not go (`withMovedRows`).
 */
export async function moveFamily(
  task: Task,
  family: readonly Task[],
  target: FamilyTarget,
  save: (task: Task, how: TaskSave) => Promise<Task>,
): Promise<Task[]> {
  const root = await save(inTarget(task, target), {
    before: task,
    previousListId: task.list_id,
  });
  const going: FamilyMove = { moved: [root], left: [] };
  try {
    await moveDescendants(task.id, family, target, save, going);
  } catch (err) {
    const stopped = stoppedFamily(going.left, task.id, false);
    throw withMovedRows(err as object, going.moved, stopped);
  }
  return going.moved;
}

/** What a new task starts with that is a copy of another. */
export type TaskCopy = Pick<
  Task,
  | 'list_id'
  | 'title'
  | 'description'
  | 'status'
  | 'priority'
  | 'effort'
  | 'scheduled_date'
  | 'scheduled_time'
  | 'scheduled_end_time'
  | 'deadline_date'
  | 'deadline_time'
  | 'deadline_reminder_days'
  | 'recurrence'
  | 'parent_id'
  | 'section_id'
  | 'color_label'
  | 'reminders'
  | 'assignees'
  | 'sound'
>;

/** A copy of `task`, as it stands, with `changed` instead. */
export function taskCopy(task: Task, changed: Partial<TaskCopy> = {}): TaskCopy {
  return {
    list_id: task.list_id,
    title: task.title,
    description: task.description,
    status: task.status,
    priority: task.priority,
    effort: task.effort,
    scheduled_date: task.scheduled_date,
    scheduled_time: task.scheduled_time,
    scheduled_end_time: task.scheduled_end_time,
    deadline_date: task.deadline_date,
    deadline_time: task.deadline_time,
    deadline_reminder_days: task.deadline_reminder_days,
    recurrence: task.recurrence,
    parent_id: task.parent_id,
    section_id: task.section_id,
    color_label: task.color_label,
    reminders: task.reminders,
    assignees: task.assignees,
    sound: task.sound,
    ...changed,
  };
}

/**
 * Copy `task` with its subtasks `family` ({@link descendantsOf}) into another
 * list. The originals stay as they are. A copy starts with nobody assigned: the
 * list has other members.
 */
export async function copyFamily(
  task: Task,
  family: readonly Task[],
  target: FamilyTarget,
  create: (copy: TaskCopy) => Promise<Task>,
): Promise<void> {
  const copy = (original: Task, parent_id: string | null) =>
    create(taskCopy(inTarget(original, target), { parent_id, assignees: [] }));
  const root = await copy(task, null);
  const parents = new Map([[task.id, root.id]]);
  // The copy of the task itself stands: a subtask's failure never reads as
  // "nothing was changed" (decision 277).
  await writeAfterLanded('subtasks', async () => {
    for (const subtask of family) {
      const parent = subtask.parent_id;
      const row = await copy(subtask, (parent != null && parents.get(parent)) || root.id);
      parents.set(subtask.id, row.id);
    }
  });
}
