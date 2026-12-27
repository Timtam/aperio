// A task goes to another list with its whole family (E13 of
// `DESIGN-write-operations.md`): its subtasks, theirs, and so on. Moved or
// copied, dragged or saved in the editor, on the desktop and on the phone, it
// is one request to the core (`host_core::task_family`).

import { writeErrorMessage } from './errors';
import type { FamilyThere } from './generated/FamilyThere';
import { moveStoppedSentence, movedSentence } from './movedOriginals';
import type { Task } from './types';

export type { FamilyRow } from './generated/FamilyRow';
export type { FamilyStopped } from './generated/FamilyStopped';
export type { FamilyThere } from './generated/FamilyThere';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** Where a family goes. */
export interface FamilyTarget {
  list_id: string;
  /** Where inside the list all of it lands, or `null` for no section. The
   *  section a task has now means something only in the list it leaves, so
   *  whoever has none in mind says so. */
  section_id: string | null;
  /** Written without times, as the person answered "Ohne Uhrzeit …" for a list
   *  that keeps whole days (`taskTimeLossQuestion`). */
  without_times?: boolean;
}

/** A task to move with its family. */
export interface FamilyMove {
  /** As the surface showed it, in the list it leaves. */
  task: Task;
  target: FamilyTarget;
  /** What an editor made of it, already in the target. */
  edited?: Task;
}

/** A task to copy. */
export interface TaskToCopy {
  task: Task;
  /** Where its copy goes, with a copy of every subtask below it. Without one:
   *  beside it, on its own. */
  target?: FamilyTarget;
}

/** The section the picker of "Move or copy" starts at for the list `listId`, `''` for
 *  none: in its own list the one `task` is in. A section means nothing in another. */
export function sectionAtFirst(
  task: Pick<Task, 'list_id' | 'section_id'> | null,
  listId: string,
): string {
  return (task?.list_id === listId ? task.section_id : null) ?? '';
}

/** The tasks that stand in the target, or wait to: the task itself first. */
export function tasksThere({ rows }: FamilyThere): Task[] {
  return rows.map((row) => row.task);
}

/**
 * What the move of a family says beyond "moved", or `null`: an original that
 * stayed, a copy that stands without a part, and a move that stopped at a
 * subtask; `statusLeft`: before the statuses of the family were changed. Those that
 * only change their section take their status first.
 */
export function familyMovedSentence(
  there: FamilyThere,
  containerName: (id: string) => string | undefined,
  t: Translate,
  { statusLeft = false }: { statusLeft?: boolean } = {},
): string | null {
  const rows = tasksThere(there);
  const { stopped } = there;
  if (stopped == null) return movedSentence(rows, containerName, t);
  const [{ from, task }] = there.rows;
  const inPlace = from === task.id;
  const how = { statusLeft: statusLeft && !inPlace, inPlace };
  return moveStoppedSentence(rows, stopped, containerName, t, how);
}

/** What the copy of a family says beyond "copied", or `null`: that it stopped
 *  at a subtask. */
export function familyCopiedSentence({ stopped }: FamilyThere, t: Translate): string | null {
  return stopped && writeErrorMessage(stopped.failure, t);
}
