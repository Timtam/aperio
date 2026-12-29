// A task goes to another list with its whole family (E13 of
// `DESIGN-write-operations.md`): its subtasks, theirs, and so on. Moved or
// copied, dragged or saved in the editor, on the desktop and on the phone, it
// is one request to the core (`host_core::task_family`).

import { writeErrorMessage } from './errors';
import type { FamilyThere } from './generated/FamilyThere';
import { moveStoppedSentence, movedSentence } from './movedOriginals';
import type { Task } from './types';

export type { FamilyMove } from './generated/FamilyMove';
export type { FamilyRow } from './generated/FamilyRow';
export type { FamilyStopped } from './generated/FamilyStopped';
export type { FamilyTarget } from './generated/FamilyTarget';
export type { FamilyThere } from './generated/FamilyThere';
export type { TaskToCopy } from './generated/TaskToCopy';

type Translate = (key: string, values?: Record<string, unknown>) => string;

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
