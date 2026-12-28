// The mobile api-client — the engine-reuse boundary for the tasks port.
//
// Mirrors the desktop's `src/api/client.ts` function names + return types so
// ported logic reads the same, but every body is a `JSON.parse` over a
// `CalFfi.*Json` bridge call. The JSON wire is the `cal_core` serde shape
// (snake_case) — identical to the desktop's Tauri payloads — so the SAME
// `@aperio/shared` domain types parse on both sides. The native module stays a
// dumb string passthrough; all marshalling lives here.

import {
  goesBy,
  hostCall,
  notePersonFound,
  type FamilyMove,
  type FamilyThere,
  type MemberRight,
  type NewTask,
  type Section,
  type StatusChange,
  type StatusChanged,
  type SubtaskCreated,
  type SubtaskToCreate,
  type Task,
  type TaskDeleted,
  type TaskEdit,
  type TaskList,
  type TaskListShare,
  type TaskSave,
  type TaskSaved,
  type TaskToCopy,
  type TaskToCreate,
  type TaskToDelete,
  type TaskUser,
} from '@aperio/shared';

import { scheduleBackgroundPush } from './syncTriggers';

export interface CreateTaskRequest extends NewTask {
  list_id: string;
}

export interface CreateSectionRequest {
  list_id: string;
  name: string;
  position: number;
  color_label?: string | null;
}

// ── Task lists ───────────────────────────────────────────────────────────────

export const listTaskLists = async (): Promise<TaskList[]> =>
  hostCall('list_task_lists');

/** Create a top-level list on this device. */
export const createTaskList = async (name: string): Promise<TaskList> => {
  const created = await hostCall('create_task_list', { name });
  scheduleBackgroundPush();
  return created;
};

export const reparentTaskList = async (
  id: string,
  parentId: string | null,
): Promise<void> => {
  await hostCall('reparent_task_list', { id, parent_id: parentId });
  scheduleBackgroundPush();
};

export const deleteTaskList = async (id: string): Promise<void> => {
  await hostCall('delete_task_list', { id });
  scheduleBackgroundPush();
};

// ── Tasks ────────────────────────────────────────────────────────────────────

export const getTasks = async (list_id: string): Promise<Task[]> =>
  hostCall('get_tasks', { list_id });

/** The bridge REJECTS (not found) for an unknown id; translate to `null` to
 *  mirror the desktop's `Task | null`.
 *
 *  `taskJson` resolves LOCAL rows only, so an EXTERNAL task (a device reminder,
 *  Vikunja, Todoist, CalDAV, Exchange) rejects — which used to surface as a false
 *  "this task no longer exists" when planning / moving / editing it. Pass the
 *  owning `listId` so the miss falls back to the list read, which routes an
 *  external list through the SWR cache (warm from the list render that opened
 *  this). Omit `listId` only where routing is impossible (e.g. a conflict-row
 *  name lookup), where `null` stays the right degradation. */
export const getTaskById = async (
  id: string,
  listId: string | null = null,
): Promise<Task | null> => {
  try {
    return await hostCall('get_task_by_id', { id });
  } catch {
    if (listId == null) return null;
    try {
      const tasks = await hostCall('get_tasks', { list_id: listId });
      return tasks.find((task) => goesBy(task, id)) ?? null;
    } catch {
      return null;
    }
  }
};

/** Create a task. Builds a `cal_core::NewTask` in the serde shape the desktop
 *  also produces: `list_id` is passed positionally; `resurface_date`/`series_id`
 *  are store-managed (sent null). `assignees` rides through to an external
 *  adapter that supports sharing (§9.7); the local store simply ignores them. A
 *  recurring task gets a stable series id, and completing one later spawns its
 *  next instance — visible on the next fetch. One its provider
 *  cannot take now is kept on this device, and comes back with `pending`. `asked`
 *  is the id of a request that may come again: it creates no second task. */
export const createTask = async (
  request: CreateTaskRequest,
  { by = 'you', asked }: Pick<TaskSave, 'by'> & { asked?: string } = {},
): Promise<Task> => {
  const newTask = {
    title: request.title,
    description: request.description,
    status: request.status,
    priority: request.priority,
    effort: request.effort,
    scheduled_date: request.scheduled_date,
    scheduled_time: request.scheduled_time,
    scheduled_end_time: request.scheduled_end_time ?? null,
    deadline_date: request.deadline_date,
    deadline_time: request.deadline_time,
    deadline_reminder_days: request.deadline_reminder_days,
    recurrence: request.recurrence ?? null,
    resurface_date: null,
    series_id: null,
    parent_id: request.parent_id,
    section_id: request.section_id,
    color_label: request.color_label,
    reminders: request.reminders,
    sound: request.sound,
    assignees: request.assignees,
  };
  const created = await hostCall('create_task', {
    list_id: request.list_id,
    task: newTask,
    asked: { by, request: asked },
  });
  scheduleBackgroundPush();
  return created;
};

/** Duplicate a task as a new top-level task in the same list (no subtree),
 *  keeping its section / colour / recurrence / reminders / dates. Mirrors the
 *  desktop duplicateTask (Ctrl+D); the copy stands alone. Returns the created copy, which may wait. */
export const duplicateTask = async (task: Task): Promise<Task> => {
  const { rows } = await copyTask({ task });
  return rows[0].task;
};

/** Full-overwrite update. Send the task exactly as read so the store-managed
 *  `series_id` / `resurface_date` round-trip. Completing a recurring task
 *  spawns its next instance (visible on the next fetch) — callers must refetch
 *  (bump dataVersion), never optimistically splice. A task goes to another list
 *  with {@link moveFamily}. */
export const updateTask = async (
  task: Task,
  { before, by = 'you' }: TaskSave,
): Promise<Task> => {
  const updated = await hostCall('update_task', { task, before, by });
  scheduleBackgroundPush();
  return updated;
};

/** Change the status of a task, and of its family with it. Fails only where the
 *  task is not there; what its writes came to is in the answer. */
export const changeTaskStatus = async (change: StatusChange): Promise<StatusChanged> => {
  try {
    const changed = await hostCall('change_task_status', { change });
    notePersonFound(changed.written);
    return changed;
  } finally {
    scheduleBackgroundPush();
  }
};

/** Save what an editor made of a task, with all it brings along: its family into
 *  another list, their statuses, its new subtasks. Fails only where the task
 *  itself was not saved, or may not have been. */
export const saveTask = async (edit: TaskEdit): Promise<TaskSaved> => {
  try {
    const saved = await hostCall('save_task', { edit });
    notePersonFound(saved.followed);
    return saved;
  } finally {
    scheduleBackgroundPush();
  }
};

/** Create a task and the subtasks staged with it. Fails as {@link saveTask}. */
export const createTaskWithSubtasks = async (task: TaskToCreate): Promise<TaskSaved> => {
  try {
    const saved = await hostCall('create_task_with_subtasks', { new: task });
    notePersonFound(saved.followed);
    return saved;
  } finally {
    scheduleBackgroundPush();
  }
};

/** Create a subtask, and have the tasks above it follow. */
export const createSubtask = async (subtask: SubtaskToCreate): Promise<SubtaskCreated> => {
  try {
    const created = await hostCall('create_subtask', { subtask });
    notePersonFound(created.above);
    return created;
  } finally {
    scheduleBackgroundPush();
  }
};

/** Delete a task, and have those above it follow. The answer has the task as it
 *  is shown until then where the deletion waits. */
export const deleteTask = async (deletion: TaskToDelete): Promise<TaskDeleted> => {
  try {
    const deleted = await hostCall('delete_task', { deletion });
    notePersonFound(deleted.above);
    return deleted;
  } finally {
    scheduleBackgroundPush();
  }
};

/** Every subtask that goes along when this task goes to another list, whichever
 *  list of its account it is in: each after its parent. */
export const taskFamily = async ({
  id,
  list_id,
}: Pick<Task, 'id' | 'list_id'>): Promise<Task[]> =>
  hostCall('task_family', { id, list_id });

/** Move a task to another list, with every subtask below it. Fails only where
 *  the task itself did not go; a stop at a subtask comes with the answer. */
export const moveFamily = async (family: FamilyMove): Promise<FamilyThere> => {
  try {
    return await hostCall('move_family', { family });
  } finally {
    scheduleBackgroundPush();
  }
};

/** Copy a task, into a list with every subtask below it or beside itself on
 *  its own. Fails only where the task itself was not copied. */
export const copyTask = async (copy: TaskToCopy): Promise<FamilyThere> => {
  try {
    return await hostCall('copy_task', { copy });
  } finally {
    scheduleBackgroundPush();
  }
};

// ── Sections ─────────────────────────────────────────────────────────────────

export const getSections = async (list_id: string): Promise<Section[]> =>
  hostCall('get_sections', { list_id });

export const createSection = async (
  request: CreateSectionRequest,
): Promise<Section> => {
  const created = await hostCall('create_section', request);
  scheduleBackgroundPush();
  return created;
};

export const updateSection = async (section: Section): Promise<Section> => {
  const updated = await hostCall('update_section', { section });
  scheduleBackgroundPush();
  return updated;
};

/** Delete a section. Pass the owning `listId` so the delete routes to the right
 *  account (external lists need it; local lists ignore it). */
export const deleteSection = async (
  id: string,
  listId: string | null = null,
): Promise<void> => {
  await hostCall('delete_section', { id, list_id: listId });
  scheduleBackgroundPush();
};

// ── Collaboration: assignees + members/sharing (§9.7) ──────────────────────────
//
// Routed Rust-side to the owning external adapter; all degrade to empty/null for
// local lists and providers without sharing. Member mutations are external-only,
// so they don't trigger a local sync push (the provider self-syncs).

/** Users assignable to a task in `listId` — its collaborator pool. Empty for
 *  local lists / providers without sharing. */
export const taskListMembers = async (listId: string): Promise<TaskUser[]> =>
  hostCall('task_list_members', { list_id: listId });

/** The connected account's identity ("me") for `listId`, to mark "assigned to
 *  me". `null` for local lists / providers without a user concept. `opened`:
 *  for what the user opened or pressed (the task editor, a status change while
 *  self-assign is on),
 *  which asks a waiting account that has nothing noted (G14); every other read
 *  answers its wait (G1, stage 1b-1b-5a). Called through `state/currentUser`,
 *  which remembers the answers. */
export const taskCurrentUser = async (
  listId: string,
  opened = false,
): Promise<TaskUser | null> =>
  hostCall('task_current_user', { list_id: listId, opened });

/** The editable membership/shares of `listId` (with rights + pending state).
 *  Empty for local / non-manageable backends. */
export const taskListShares = async (
  listId: string,
): Promise<TaskListShare[]> =>
  hostCall('task_list_shares', { list_id: listId });

/** Directory search for users to add to `listId` (Vikunja). Empty for backends
 *  without a directory (Todoist invites by raw email). */
export const taskSearchUsers = async (
  listId: string,
  query: string,
): Promise<TaskUser[]> =>
  hostCall('task_search_users', { list_id: listId, query });

/** Add/invite a member. `memberRef` is the provider's add key (Vikunja
 *  username, Todoist email); `right` is null where the backend has no roles. */
export const taskAddMember = async (
  listId: string,
  memberRef: string,
  right: MemberRight | null,
): Promise<void> => {
  await hostCall('task_add_member', { list_id: listId, member_ref: memberRef, right });
};

/** Remove a member from `listId` (`memberRef` = the provider's remove key). */
export const taskRemoveMember = async (
  listId: string,
  memberRef: string,
): Promise<void> => {
  await hostCall('task_remove_member', { list_id: listId, member_ref: memberRef });
};

/** Change a member's `right` on `listId` (Vikunja). */
export const taskSetMemberRight = async (
  listId: string,
  memberRef: string,
  right: MemberRight,
): Promise<void> => {
  await hostCall('task_set_member_right', { list_id: listId, member_ref: memberRef, right });
};
