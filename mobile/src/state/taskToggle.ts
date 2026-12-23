import {
  cascadeWaits,
  deletionMayWait,
  familyNotAllSentence,
  failureOfWrites,
  oncePerPress,
  planAncestorRecompute,
  planStatusCascade,
  selfAssignOnStatusChange,
  todayIsoKey,
  writeAfterLanded,
  writeErrorMessage,
  writeStatusLanded,
} from '@aperio/shared';
import type {
  CurrentUserRead,
  StatusWrite,
  Task,
  TaskList,
  TaskStatus,
} from '@aperio/shared';

import { deleteTask, updateTask } from '../api/client';
import { logLine } from '../api/logs';
import { currentUserForPress } from './currentUser';
import {
  canStoreInProgress,
  effectiveForList,
  nextCheckoffStatus,
  readTaskBehaviour,
} from './taskBehaviour';
import { withWaiting } from './waitingWords';

/** Apply each planned status write via update_task against `snapshot` (the task
 *  set the planner saw). Preserves an existing completion time, stamps a fresh
 *  one only on a newly-completed task, and honours the planner's auto-date
 *  companion (`scheduledDate !== undefined` = overwrite, else leave). When
 *  `autoSelfAssign` is on, also self-assigns me on a →in_progress/→completed of
 *  an unassigned task and drops only me on →open (shared lists with an identity).
 *  Shared by the check-off cascade, the ancestor recompute, and the editor
 *  cascade. `myPerson`: the press's reader of me, so a press asks each list
 *  once however many tasks it writes (the editor passes the one it read the
 *  task's own with). Gives the saved tasks back: some may wait. They go into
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
    null,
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
  /** The task you checked off, where it is one of them. */
  pressed: string | null,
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
  // says "nothing was changed" (decision 277); the checked task's refusal
  // beside a relative whose answer was lost names both
  // (`refusedBesideMayStand`). But not all of them may wait then
  // (`cascadeWaits`). Mirrors the desktop.
  const waits = cascadeWaits(pressed, snapshot);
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
 * A check-off that did not go through whole, said by [`checkOffErrorMessage`]:
 * `task` is what failed. Where the task itself changed — its save stood in part
 * with its status — while part of its family did not (review round 20 of #128),
 * `family` is what failed of that, said after it. `saved` are the tasks of it
 * that were saved: some may wait.
 */
export class CheckOffFailure {
  constructor(
    readonly task: unknown,
    readonly family: readonly unknown[],
    readonly saved: readonly Task[],
  ) {}
}

/** What a failed check-off or status change says: the desktop's
 *  `useTaskStatusActions` sentences. */
export async function checkOffErrorMessage(
  err: unknown,
  t: (key: string, vars?: Record<string, unknown>) => string,
): Promise<string> {
  if (!(err instanceof CheckOffFailure)) return writeErrorMessage(err, t);
  const sentence = writeErrorMessage(err.task, t);
  const family = familyNotAllSentence(err.family, t);
  return withWaiting(family ? `${sentence} ${family}` : sentence, err.saved, t, { many: true });
}

/** A check-off's writes, `task` first: where its own save stood in part with
 *  its status, what of the family failed goes with it, as on the desktop. */
async function applyCheckOff(
  task: Task,
  writes: StatusWrite[],
  snapshot: Task[],
  autoSelfAssign: boolean,
): Promise<Task[]> {
  const { failures, saved } = await tryStatusWrites(
    writes,
    snapshot,
    autoSelfAssign,
    task.id,
  );
  if (failures.length === 0) return saved;
  const own = failures.find((failure) => failure.taskId === task.id);
  if (own && writeStatusLanded(own.err)) {
    const rest = failures.filter((failure) => failure !== own);
    throw new CheckOffFailure(
      own.err,
      rest.map((failure) => failure.err),
      saved,
    );
  }
  throw new CheckOffFailure(
    failureOfWrites(
      'cascade',
      failures.map((failure) => failure.err),
      saved.length > 0,
    ),
    [],
    saved,
  );
}

/**
 * Recompute a parent's (and further ancestors') status after a subtask was
 * created or deleted, honouring the synced cascade-coupling + auto-date knobs —
 * the mobile twin of the desktop TaskDialog's applyAncestorWrites. `snapshot`
 * must already reflect the mutation (the created task present / the deleted task
 * removed). A no-op when coupling is off. `myPerson`: the reader of me of the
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
  parentId: string,
  snapshot: Task[],
): Promise<{ writes: StatusWrite[]; autoSelfAssign: boolean }> {
  const behaviour = await readTaskBehaviour();
  // Resolve cascade/auto-date for the parent's OWN list (subtasks stay in it),
  // so a per-list override applies; fall back to globals if the parent is gone.
  const parent = snapshot.find((tk) => tk.id === parentId);
  const eff = parent
    ? effectiveForList(behaviour, parent.list_id)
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
 * Delete `task`, whose list holds `family`, and let its parents follow (removing
 * the last open subtask can complete the parent). What waits comes back: the
 * task as it is shown until then (`shown`), and the parents (`above`). Where a
 * parent is done with it, the deletion cannot wait ([`deletionMayWait`]).
 * `gone` once the task itself is no more. A failure of its parents is a later
 * step's (277).
 */
export async function deleteTaskOfFamily(
  task: Task,
  family: Task[],
  gone: () => void,
): Promise<{ shown: Task | null; above: Task[] }> {
  const rest = family.filter((row) => row.id !== task.id);
  const { writes, autoSelfAssign } =
    task.parent_id == null
      ? { writes: [], autoSelfAssign: false }
      : await planAncestors(task.parent_id, rest);
  const shown = await deleteTask(task, { mayWait: deletionMayWait(writes) });
  if (shown == null) gone();
  const above = await writeAfterLanded('cascade', () =>
    applyStatusWrites(writes, rest, autoSelfAssign),
  );
  return { shown, above };
}

/** All descendants of `parentId` (children, grandchildren, …) in `all` — the
 *  mobile twin of the desktop TaskDialog's collectDescendants. */
export function collectDescendants(parentId: string, all: Task[]): Task[] {
  const out: Task[] = [];
  const stack: string[] = [parentId];
  // Visit every task at most once — external providers can deliver a
  // parent cycle, which would otherwise loop (and grow `out`) forever.
  const seen = new Set<string>([parentId]);
  while (stack.length > 0) {
    const id = stack.pop();
    if (id == null) continue;
    for (const tk of all) {
      if (tk.parent_id === id && !seen.has(tk.id)) {
        seen.add(tk.id);
        out.push(tk);
        stack.push(tk.id);
      }
    }
  }
  return out;
}

/**
 * Cascade a status change made via the task EDITOR to the family — the mobile
 * twin of the desktop TaskDialog's planStatusCascade with the ROOT write
 * FILTERED OUT (the editor already wrote the root with its full field set, so
 * re-applying it from the snapshot would clobber the other edited fields).
 * `snapshot` MUST reflect the root's NEW status (and any post-edit list moves)
 * so the up/down cascade reads a coherent state. Honours the per-list cascade +
 * auto-date knobs, like the check-off path. Gives the saved tasks back: some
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
    null,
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

// The one shared check-off path for every task surface (TasksScreen + the
// WeekScreen calendar chips) — the mobile twin of the desktop
// useTaskStatusToggle. It reads the synced task-behaviour prefs fresh on each
// call (so a knob changed in Settings or on another device takes effect
// immediately), picks the next status per the check-off mode, plans the status
// cascade (honouring the coupling + auto-date knobs), and applies every write.
// The caller refetches afterwards and announces using the returned new status.

/** The tasks a check-off is under way for. */
const underWay = new Set<string>();

/**
 * Check off `task`: compute its next status (honouring check-off mode +
 * `supports_in_progress`), plan the cascade (status coupling + auto-date), and
 * apply every resulting write via update_task. Returns the task's NEW status
 * and the saved tasks (for the caller's announce, `checkOffAnnounce`), or `null`
 * when nothing changed.
 *
 * A second tap before the first is through is the first again, from a row that
 * has not changed yet: it does nothing. The bridge would only start it once the
 * first has ended, and a repeating task could be done for its next turn too.
 *
 * `list` is the task's owning list (for the `supports_in_progress` capability);
 * `allTasks` is the full snapshot the planner walks for parents/children.
 */
export async function applyTaskToggle(
  task: Task,
  list: TaskList | undefined,
  allTasks: Task[],
): Promise<CheckedOff | null> {
  if (underWay.has(task.id)) return null;
  underWay.add(task.id);
  try {
    return await checkOff(task, list, allTasks);
  } finally {
    underWay.delete(task.id);
  }
}

async function checkOff(
  task: Task,
  list: TaskList | undefined,
  allTasks: Task[],
): Promise<CheckedOff | null> {
  // The moment of the tap, for measuring how long the write takes to leave:
  // the host logs the provider request, this line the start (TODO B13, 218).
  void logLine('info', 'task check-off: started');
  const behaviour = await readTaskBehaviour();
  const canInProgress = canStoreInProgress(list);
  const nextStatus = nextCheckoffStatus(task.status, behaviour.checkoffMode, canInProgress);
  if (nextStatus === task.status) return null;
  // Cascade + auto-date resolve PER-LIST (override per field, else global), so a
  // list flagged differently behaves so here too — matching the desktop. The
  // check-off MODE stays global (it's not per-list).
  const eff = effectiveForList(behaviour, task.list_id);
  const writes = planStatusCascade(task.id, nextStatus, allTasks, {
    cascadeEnabled: eff.cascade,
    // Auto-date pins a dateless task to today as it enters in_progress (the
    // planner only applies it to such writes). Skip it where the provider can't
    // store in_progress — nothing would persist. Off → omit todayKey entirely.
    ...(eff.autoDate && canInProgress ? { todayKey: todayIsoKey() } : {}),
  });
  if (writes.length === 0) return null;
  const saved = await applyCheckOff(task, writes, allTasks, behaviour.autoSelfAssign);
  return { status: nextStatus, saved };
}

/**
 * Set `task` to a SPECIFIC status (not a toggle) and cascade — the mobile twin
 * of the desktop useTaskStatusActions `set`. Used where a surface knows the
 * exact target state (e.g. the day-start review's "Mark done"). Reads the synced
 * task-behaviour fresh, resolves cascade/auto-date PER-LIST, plans the status
 * cascade, and applies every write. A no-op when the planner emits nothing.
 *
 * `list` is the task's owning list (for `supports_in_progress`); `allTasks` is
 * the snapshot the planner walks. The caller refetches + announces afterwards.
 * Returns the saved tasks, the ones the cascade also touched among them, so the
 * caller can append the canonical "N related tasks also updated" suffix,
 * matching the desktop status action.
 */
export async function setTaskStatusTo(
  task: Task,
  status: TaskStatus,
  list: TaskList | undefined,
  allTasks: Task[],
): Promise<Task[]> {
  void logLine('info', `task status change to ${status}: started`);
  const behaviour = await readTaskBehaviour();
  const canInProgress = canStoreInProgress(list);
  const eff = effectiveForList(behaviour, task.list_id);
  const writes = planStatusCascade(task.id, status, allTasks, {
    cascadeEnabled: eff.cascade,
    // Auto-date only pins a dateless task entering in_progress (the planner
    // applies it to such writes only); skip where the provider can't store it.
    ...(eff.autoDate && canInProgress ? { todayKey: todayIsoKey() } : {}),
  });
  return applyCheckOff(task, writes, allTasks, behaviour.autoSelfAssign);
}

/** What a check-off made: the task's new status, and the tasks as saved. */
export interface CheckedOff {
  status: TaskStatus;
  saved: Task[];
}

/** What a check-off says: [`statusAnnounce`], and what of it waits. */
export function checkOffAnnounce(
  t: (key: string, vars?: Record<string, unknown>) => string,
  { status, saved }: CheckedOff,
  title: string,
): Promise<string> {
  return withWaiting(statusAnnounce(t, status, title), saved, t);
}

/** The announce message for a check-off's resulting status. */
export function statusAnnounce(
  t: (key: string, vars?: Record<string, unknown>) => string,
  status: TaskStatus,
  title: string,
): string {
  switch (status) {
    case 'completed':
      return t('mobile.completed', { title });
    case 'in_progress':
      return t('views.tasks.inProgressAnnounce', { title });
    case 'open':
    default:
      return t('mobile.reopened', { title });
  }
}
