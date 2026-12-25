// What the core answers to a changed status, a new subtask and a deleted task,
// for tests of the surfaces that ask for it.

import type {
  StatusChange,
  StatusChanged,
  StatusesWritten,
  SubtaskCreated,
  SubtaskToCreate,
  TaskDeleted,
  TaskToDelete,
} from '@aperio/shared';
import type { Task, TaskStatus } from '../api/types';

/** The change a `change_task_status` call asked for. */
export const statusAsked = (payload: unknown) => (payload as { change: StatusChange }).change;

/** The subtask a `create_subtask` call asked for. */
export const subtaskAsked = (payload: unknown) => (payload as { subtask: SubtaskToCreate }).subtask;

/** The task a `delete_task` call asked to be gone. */
export const deletionAsked = (payload: unknown) =>
  (payload as { deletion: TaskToDelete }).deletion;

/** What was written of a family: nothing, but for `more`. */
export const written = (more: Partial<StatusesWritten> = {}): StatusesWritten => ({
  saved: [],
  own_failure: null,
  failures: [],
  person_found: false,
  ...more,
});

/** `task` took `status`, and `more` is what else became of its family. */
export const statusTaken = (
  task: Task,
  status: TaskStatus,
  { saved = [], ...more }: Partial<StatusesWritten> = {},
): StatusChanged => ({
  status,
  others: saved.length + (more.failures?.length ?? 0),
  written: written({ saved: [{ ...task, status }, ...saved], ...more }),
});

/** `task` did not take `status` for `own_failure`, and `more` is what became of
 *  its family. */
export const statusNotTaken = (
  status: TaskStatus,
  own_failure: StatusesWritten['own_failure'],
  more: Partial<StatusesWritten> = {},
): StatusChanged => ({
  status,
  others: (more.saved?.length ?? 0) + (more.failures?.length ?? 0),
  written: written({ ...more, own_failure }),
});

/** `task` is gone, and nothing above it changed. */
export const TASK_GONE: TaskDeleted = { waits: null, above: written() };

/** `task` as created, and nothing above it changed. */
export const subtaskStands = (task: Task): SubtaskCreated => ({ task, above: written() });
