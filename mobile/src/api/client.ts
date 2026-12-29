// The mobile api-client of the tasks: what a screen asks of the host
// (`hostCall`), with the push that follows a change. Its function names are the
// desktop's (`src/api/client.ts`), so ported logic reads the same.

import {
  createSection as writeNewSection,
  deleteSection as removeSection,
  goesBy,
  hostCall,
  setSectionColor as colorSection,
  updateSection as writeSection,
  type MemberRight,
  type NewTask,
  type Task,
  type TaskList,
  type TaskListShare,
  type TaskSave,
  type TaskUser,
} from '@aperio/shared';

import { scheduleBackgroundPush } from './syncTriggers';

export interface CreateTaskRequest extends NewTask {
  list_id: string;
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

/** The task `id`, or `null` where there is none.
 *
 *  By its id alone the host finds the tasks of this device; one of an account (a
 *  device reminder, Vikunja, Todoist, CalDAV, Exchange) it finds in its list.
 *  Pass the owning `listId`, or a task that is there reads as "this task no
 *  longer exists" when it is planned, moved or edited. Omit it only where the
 *  list is not known (a conflict row's name), where `null` is right. */
export const getTaskById = async (
  id: string,
  listId: string | null = null,
): Promise<Task | null> => {
  const own = await hostCall('get_task_by_id', { id }).catch(() => null);
  if (own !== null || listId === null) return own;
  const tasks = await getTasks(listId).catch(() => []);
  return tasks.find((task) => goesBy(task, id)) ?? null;
};

/** Create a task. `assignees` rides through to an external adapter that supports
 *  sharing (§9.7); the local store simply ignores them. A
 *  recurring task gets a stable series id, and completing one later spawns its
 *  next instance — visible on the next fetch. One its provider
 *  cannot take now is kept on this device, and comes back with `pending`. `asked`
 *  is the id of a request that may come again: it creates no second task. */
export const createTask = async (
  request: CreateTaskRequest,
  { by = 'you', asked }: Pick<TaskSave, 'by'> & { asked?: string } = {},
): Promise<Task> => {
  const { list_id, ...task } = request;
  const created = await hostCall('create_task', { list_id, task, asked: { by, request: asked } });
  scheduleBackgroundPush();
  return created;
};

/** Full-overwrite update. Send the task exactly as read so the store-managed
 *  `series_id` / `resurface_date` round-trip. Completing a recurring task
 *  spawns its next instance (visible on the next fetch) — callers must refetch
 *  (bump dataVersion), never optimistically splice. */
export const updateTask = async (
  task: Task,
  { before, by = 'you' }: TaskSave,
): Promise<Task> => {
  const updated = await hostCall('update_task', { task, before, by });
  scheduleBackgroundPush();
  return updated;
};

/** Every subtask that goes along when this task goes to another list, whichever
 *  list of its account it is in: each after its parent. */
export const taskFamily = async ({
  id,
  list_id,
}: Pick<Task, 'id' | 'list_id'>): Promise<Task[]> =>
  hostCall('task_family', { id, list_id });

// ── Sections ─────────────────────────────────────────────────────────────────

// What is written of a section shows wherever its list's are (`shared/sections.ts`).

/** `write`, sent to your other devices once it is done. */
const alsoSent =
  <Taken extends unknown[], T>(write: (...taken: Taken) => Promise<T>) =>
  async (...taken: Taken): Promise<T> => {
    const answer = await write(...taken);
    scheduleBackgroundPush();
    return answer;
  };

export const createSection = alsoSent(writeNewSection);
export const updateSection = alsoSent(writeSection);
/** Delete a section, by its id and its list's. */
export const deleteSection = alsoSent(removeSection);
/** Give a section (its id, its list's) a colour label, or none (`null`). */
export const setSectionColor = alsoSent(colorSection);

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
