import {
  idNow,
  cascadeWaits,
  failureOfWrites,
  oncePerPress,
  planAncestorRecompute,
  planStatusCascade,
  selfAssignOnStatusChange,
  todayIsoKey,
} from '@aperio/shared';
import type {
  CurrentUserRead,
  SavedBy,
  StatusChanged,
  StatusPress,
  StatusWrite,
  Task,
  TaskList,
  TaskStatus,
} from '@aperio/shared';

import { changeTaskStatus, updateTask } from '../api/client';
import { logLine } from '../api/logs';
import { currentUserForPress } from './currentUser';
import { canStoreInProgress, effectiveForList, readTaskBehaviour } from './taskBehaviour';
import { statusPressed } from './waitingWords';

type Translate = (key: string, vars?: Record<string, unknown>) => string;

/** Apply each planned status write via update_task against `snapshot` (the task
 *  set the planner saw). Preserves an existing completion time, stamps a fresh
 *  one only on a newly-completed task, and honours the planner's auto-date
 *  companion (`scheduledDate !== undefined` = overwrite, else leave). When
 *  `autoSelfAssign` is on, also self-assigns me on a →in_progress/→completed of
 *  an unassigned task and drops only me on →open (shared lists with an identity).
 *  Shared by the editor's ancestor recompute and its cascade. `myPerson`: the
 *  press's reader of me, so a press asks each list once however many tasks it
 *  writes (the editor passes the one it read the task's own with). Gives the saved tasks back: some may wait. They go into
 *  `kept` too, which holds them where another write failed. */
export async function applyStatusWrites(
  writes: StatusWrite[],
  snapshot: Task[],
  autoSelfAssign: boolean,
  since?: Map<string, Task>,
  myPerson: CurrentUserRead = oncePerPress(currentUserForPress),
  kept: Task[] = [],
): Promise<Task[]> {
  const { failures, saved } = await tryStatusWrites(
    writes,
    snapshot,
    autoSelfAssign,
    since,
    myPerson,
  );
  kept.push(...saved);
  if (failures.length > 0) {
    throw failureOfWrites(
      'cascade',
      failures.map((failure) => failure.err),
      saved.length > 0,
    );
  }
  return saved;
}

/** [`applyStatusWrites`]'s writes, every one attempted: the failures as they
 *  came, by the task each write was planned for, and the tasks as the others
 *  saved them. `since`: rows written after the plan, by the id it names them
 *  under — a task a list change moved has a new id there (review round 20 of
 *  #128). */
async function tryStatusWrites(
  writes: StatusWrite[],
  snapshot: Task[],
  autoSelfAssign: boolean,
  since: Map<string, Task> = new Map(),
  myPerson: CurrentUserRead = oncePerPress(currentUserForPress),
): Promise<{ failures: { taskId: string; err: unknown }[]; saved: Task[] }> {
  const failures: { taskId: string; err: unknown }[] = [];
  const saved: Task[] = [];
  if (writes.length === 0) return { failures, saved };
  const byId = new Map(snapshot.map((t) => [t.id, t]));
  const nowIso = new Date().toISOString();
  // The first rejection no longer ends the round. A cascade is N separate
  // provider writes with no transaction behind them, so stopping early left an
  // arbitrary prefix applied and the rest not — and which prefix depended on
  // nothing the user could see. Every write is attempted; the first error is
  // kept and thrown at the end, so each caller's existing `catch` still
  // announces exactly as before — but where another write landed, it never
  // says "nothing was changed" (decision 277). But not all of them may wait
  // then (`cascadeWaits`). Mirrors the desktop.
  const waits = cascadeWaits(null, snapshot);
  for (const w of writes) {
    const target = since.get(w.taskId) ?? byId.get(w.taskId);
    if (target == null) continue;
    // "me" is resolved per the task's list (session-cached; a press asks a
    // waiting account where nobody is known, G14, once per list for the whole
    // press); a list with no identity yields null → the helper no-ops, as does
    // the setting being off.
    const me = autoSelfAssign ? await myPerson(target.list_id) : null;
    const nextAssignees = selfAssignOnStatusChange(
      w.status,
      target.assignees,
      me,
      autoSelfAssign,
    );
    try {
      const row = await updateTask(
        {
          ...target,
          status: w.status,
          completed_at: w.status === 'completed' ? (target.completed_at ?? nowIso) : null,
          assignees: nextAssignees ?? target.assignees,
          scheduled_date:
            w.scheduledDate !== undefined ? w.scheduledDate : target.scheduled_date,
        },
        { before: target, mayWait: waits.mayWait(w.taskId) },
      );
      saved.push(row);
    } catch (err) {
      failures.push({ taskId: w.taskId, err });
      waits.failed(w.taskId, err);
    }
  }
  return { failures, saved };
}

/**
 * Recompute a parent's (and further ancestors') status after the editor created
 * a subtask, honouring the synced cascade-coupling + auto-date knobs —
 * the mobile twin of the desktop TaskDialog's applyAncestorWrites. `snapshot`
 * must already hold the created task. A no-op when coupling is off. `myPerson`: the reader of me of the
 * press it follows, if any (the editor's save), so it asks a list once. Gives
 * the saved tasks back: some may wait.
 */
export async function recomputeAncestors(
  parentId: string,
  snapshot: Task[],
  myPerson?: CurrentUserRead,
): Promise<Task[]> {
  const { writes, autoSelfAssign } = await planAncestors(parentId, snapshot);
  return applyStatusWrites(writes, snapshot, autoSelfAssign, undefined, myPerson);
}

/** The writes [`recomputeAncestors`] would make, with the self-assign knob. */
async function planAncestors(
  parent: string,
  snapshot: Task[],
): Promise<{ writes: StatusWrite[]; autoSelfAssign: boolean }> {
  const behaviour = await readTaskBehaviour();
  const parentId = idNow(parent, snapshot);
  // Resolve cascade/auto-date for the parent's OWN list (subtasks stay in it),
  // so a per-list override applies; fall back to globals if the parent is gone.
  const row = snapshot.find((tk) => tk.id === parentId);
  const eff = row
    ? effectiveForList(behaviour, row.list_id)
    : { cascade: behaviour.cascadeEnabled, autoDate: behaviour.autoDate };
  const writes = eff.cascade
    ? planAncestorRecompute(parentId, snapshot, {
        cascadeEnabled: eff.cascade,
        ...(eff.autoDate ? { todayKey: todayIsoKey() } : {}),
      })
    : [];
  return { writes, autoSelfAssign: behaviour.autoSelfAssign };
}

/**
 * Cascade a status change made via the task EDITOR to the family — the mobile
 * twin of the desktop TaskDialog's planStatusCascade with the ROOT write
 * FILTERED OUT (the editor already wrote the root with its full field set, so
 * re-applying it from the snapshot would clobber the other edited fields).
 * `snapshot` MUST reflect the root's NEW status (and any post-edit list moves)
 * so the up/down cascade reads a coherent state. Honours the per-list cascade +
 * auto-date knobs. Gives the saved tasks back: some
 * may wait. `kept` as in [`applyStatusWrites`].
 */
export async function cascadeEditorStatus(
  taskId: string,
  newStatus: TaskStatus,
  listId: string,
  list: TaskList | undefined,
  snapshot: Task[],
  since?: Map<string, Task>,
  myPerson?: CurrentUserRead,
  kept?: Task[],
): Promise<Task[]> {
  const { writes, autoSelfAssign } = await planEditorStatus(
    taskId,
    newStatus,
    listId,
    list,
    snapshot,
  );
  return applyStatusWrites(writes, snapshot, autoSelfAssign, since, myPerson, kept);
}

/** Whether the editor's status change passes anything on to the family:
 *  the writes [`cascadeEditorStatus`] would make, counted. A move that stops
 *  before them says so only when there were any (review round 2 of #311). */
export async function editorStatusFollows(
  taskId: string,
  newStatus: TaskStatus,
  listId: string,
  list: TaskList | undefined,
  snapshot: Task[],
): Promise<boolean> {
  const { writes } = await planEditorStatus(taskId, newStatus, listId, list, snapshot);
  return writes.length > 0;
}

/**
 * [`cascadeEditorStatus`] after a root whose save stood in part with its
 * status (review rounds 17 and 18 of #128): every write attempted, the
 * failures as they came, for the editor's sentence — the desktop's
 * `followFamily`. The tasks as saved go into `kept`: some may wait.
 */
export async function followEditorStatus(
  taskId: string,
  newStatus: TaskStatus,
  listId: string,
  list: TaskList | undefined,
  snapshot: Task[],
  kept: Task[],
  myPerson?: CurrentUserRead,
): Promise<unknown[]> {
  const { writes, autoSelfAssign } = await planEditorStatus(
    taskId,
    newStatus,
    listId,
    list,
    snapshot,
  );
  const { failures, saved } = await tryStatusWrites(
    writes,
    snapshot,
    autoSelfAssign,
    undefined,
    myPerson,
  );
  kept.push(...saved);
  return failures.map((failure) => failure.err);
}

/** The family's writes an editor's status change makes, the root's own left
 *  out, with the self-assign knob. */
async function planEditorStatus(
  taskId: string,
  newStatus: TaskStatus,
  listId: string,
  list: TaskList | undefined,
  snapshot: Task[],
): Promise<{ writes: StatusWrite[]; autoSelfAssign: boolean }> {
  const behaviour = await readTaskBehaviour();
  const canInProgress = canStoreInProgress(list);
  const eff = effectiveForList(behaviour, listId);
  const writes = planStatusCascade(taskId, newStatus, snapshot, {
    cascadeEnabled: eff.cascade,
    ...(eff.autoDate && canInProgress ? { todayKey: todayIsoKey() } : {}),
  }).filter((w) => w.taskId !== taskId);
  return { writes, autoSelfAssign: behaviour.autoSelfAssign };
}

// The one shared check-off path for every task surface: the task list, the
// calendar's chips, the subtasks in the editor, the day-start review and the
// home screen's widget. What a press means for the task's family, for its day
// and for who does it is the core's (`host_core::task_status`); the desktop's
// `useTaskStatusActions` asks the same of it.

/** The tasks a check-off is under way for. */
const underWay = new Set<string>();

/**
 * A press on the check box of `task`; `null` where one is under way.
 *
 * A second tap before the first is through is the first again, from a row that
 * has not changed yet: it does nothing. The bridge would only start it once the
 * first has ended, and a repeating task could be done for its next turn too.
 *
 * `by` says where the tap was: what the provider turns away of one on the home
 * screen's widget stays in the list of the pending changes.
 */
export function applyTaskToggle(
  task: Task,
  { by = 'you' }: { by?: SavedBy } = {},
): Promise<StatusChanged> | null {
  if (underWay.has(task.id)) return null;
  underWay.add(task.id);
  // The moment of the tap, for measuring how long the write takes to leave:
  // the host logs the provider request, this line the start (TODO B13, 218).
  void logLine('info', 'task check-off: started');
  return changeTaskStatus({ task, today: todayIsoKey(), by }).finally(() => {
    underWay.delete(task.id);
  });
}

/** [`applyTaskToggle`] on a screen, with what to say about it. */
export async function checkOff(task: Task, t: Translate): Promise<StatusPress | null> {
  const change = applyTaskToggle(task);
  if (change == null) return null;
  return statusPressed(change, task.title, (became) => statusAnnounce(t, became, task.title), t);
}

/** Set `task` to `status`, where a surface knows it outright ("Mark done"). */
export function setTaskStatusTo(
  task: Task,
  status: TaskStatus,
  t: Translate,
  /** The surface's own sentence for the task itself. */
  done: string = statusAnnounce(t, status, task.title),
): Promise<StatusPress> {
  void logLine('info', `task status change to ${status}: started`);
  return statusPressed(
    changeTaskStatus({ task, status, today: todayIsoKey() }),
    task.title,
    () => done,
    t,
  );
}

/** The announce message for a check-off's resulting status. */
function statusAnnounce(t: Translate, status: TaskStatus, title: string): string {
  switch (status) {
    case 'completed':
      return t('mobile.completed', { title });
    case 'in_progress':
      return t('views.tasks.inProgressAnnounce', { title });
    case 'cancelled':
      return t('views.tasks.cancelledAnnounce', { title });
    case 'open':
      return t('mobile.reopened', { title });
  }
}
