import { beforeEach, describe, expect, it, vi } from 'vitest';

import { refusedBesideMayStand } from '@aperio/shared';
import type { StatusWrite, Task, TaskSave } from '@aperio/shared';
import { Facts, coreError, rejected, rejectionOf } from '../testing/coreErrors';

/**
 * The phone's status cascade (`applyStatusWrites`, the twin of the desktop's
 * `applyCascade`): every write is attempted, and where another write of the
 * cascade landed or may have, the failure it throws never says "nothing was
 * changed" (decision 277). The phone has no test runner of its own, so its module runs
 * here.
 */

const { updateTask, deleteTask, pendingChanges, pressMe, BEHAVIOUR } = vi.hoisted(() => ({
  updateTask: vi.fn(),
  deleteTask: vi.fn(),
  pendingChanges: vi.fn(async () => ({ accounts: [], changes: [] })),
  pressMe: vi.fn(async (_listId: string) => null),
  BEHAVIOUR: { autoSelfAssign: false },
}));
vi.mock('../../mobile/src/api/client', () => ({ deleteTask, updateTask }));
vi.mock('../../mobile/src/api/accounts', () => ({ listAccounts: async () => [] }));
vi.mock('../../mobile/src/api/pendingChanges', () => ({ pendingChanges }));
vi.mock('../../mobile/src/api/logs', () => ({ logLine: async () => undefined }));
vi.mock('../../mobile/src/state/currentUser', () => ({
  currentUserForPress: pressMe,
}));
vi.mock('../../mobile/src/state/taskBehaviour', () => ({
  canStoreInProgress: () => true,
  effectiveForList: () => ({ cascade: true, autoDate: false }),
  nextCheckoffStatus: () => 'completed',
  readTaskBehaviour: async () => ({ autoSelfAssign: BEHAVIOUR.autoSelfAssign }),
}));

/** Through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_TASK_TOGGLE = '../../mobile/src/state/taskToggle';
type ApplyStatusWrites = (
  writes: StatusWrite[],
  snapshot: Task[],
  autoSelfAssign: boolean,
) => Promise<Task[]>;
async function applyStatusWrites(...args: Parameters<ApplyStatusWrites>): Promise<Task[]> {
  const phoneModule = (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as {
    applyStatusWrites: ApplyStatusWrites;
  };
  return phoneModule.applyStatusWrites(...args);
}

const task = (id: string) =>
  ({ id, list_id: 'L1', title: id, status: 'open', assignees: [] }) as unknown as Task;
const SNAPSHOT = [task('root'), task('kid')];
const WRITES = [
  { taskId: 'root', status: 'completed' },
  { taskId: 'kid', status: 'completed' },
] as StatusWrite[];
const BUSY = coreError(Facts.busy());

// Braces: a function returned from beforeEach runs as its teardown.
beforeEach(() => {
  updateTask.mockReset();
  deleteTask.mockReset();
  pendingChanges.mockClear();
  pressMe.mockClear();
  BEHAVIOUR.autoSelfAssign = false;
});

describe('the phone status cascade (277)', () => {
  it('reads a busy write as partly saved once another write landed', async () => {
    updateTask.mockRejectedValueOnce(BUSY).mockResolvedValueOnce({});
    expect(await rejectionOf(applyStatusWrites(WRITES, SNAPSHOT, false))).toEqual(
      rejected(Facts.partlySaved('cascade', Facts.busy())),
    );
    expect(updateTask).toHaveBeenCalledTimes(2);
  });

  it('keeps the busy refusal when nothing landed', async () => {
    updateTask.mockRejectedValue(BUSY);
    await expect(applyStatusWrites(WRITES, SNAPSHOT, false)).rejects.toEqual(BUSY);
  });

  it('reads a busy write as partly saved when another write may have landed', async () => {
    // The second write's answer is lost: it may stand.
    updateTask
      .mockRejectedValueOnce(BUSY)
      .mockRejectedValueOnce({ code: 'network', message: 'connection reset' });
    expect(await rejectionOf(applyStatusWrites(WRITES, SNAPSHOT, false))).toEqual(
      rejected(Facts.partlySaved('cascade', Facts.busy())),
    );
  });
});

describe('the family after a root saved in part with its status', () => {
  it('tries every write and hands back each failure as it came', async () => {
    // Review round 18 of #128: wrapped as the cascade's, its reason repeated
    // the root's sentence, unlike the desktop's.
    const kid = (id: string) =>
      ({ ...task(id), parent_id: 'root' }) as unknown as Task;
    const family = [{ ...task('root'), status: 'completed' } as Task, kid('k1'), kid('k2')];
    updateTask.mockRejectedValueOnce(BUSY).mockResolvedValueOnce({});
    const phoneModule = (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as {
      followEditorStatus: (
        taskId: string,
        status: string,
        listId: string,
        list: undefined,
        snapshot: Task[],
        kept: Task[],
      ) => Promise<unknown[]>;
    };
    const saved: Task[] = [];
    const failures = await phoneModule.followEditorStatus(
      'root',
      'completed',
      'L1',
      undefined,
      family,
      saved,
    );
    expect(failures).toEqual([BUSY]);
    // What the others were saved as: some may wait.
    expect(saved).toEqual([{}]);
    expect(updateTask).toHaveBeenCalledTimes(2);
  });
});

describe('the phone check-off of a task saved in part with its status', () => {
  it('says the task, then what of its family did not take', async () => {
    // Review round 20 of #128: the family's failure was dropped, unlike on
    // the desktop.
    const kid = { ...task('kid'), parent_id: 'root' } as unknown as Task;
    updateTask
      .mockRejectedValueOnce(coreError(Facts.partlySaved('assignees', Facts.busy())))
      .mockRejectedValueOnce(BUSY);
    const phoneModule = (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as {
      setTaskStatusTo: (task: Task, status: string, list: undefined, all: Task[]) => Promise<Task[]>;
      checkOffErrorMessage: (err: unknown, t: (key: string) => string) => Promise<string>;
    };
    const failure = await phoneModule
      .setTaskStatusTo(task('root'), 'completed', undefined, [task('root'), kid])
      .then(() => null, (err: unknown) => err);
    const said = await phoneModule.checkOffErrorMessage(failure, (key) => key);
    expect(said).toContain('dialogs.event.writeError.partlySaved');
    expect(said).toContain('dialogs.task.subtasks.familyNotAll');
  });

  it('says nothing of a family member whose save stood in part with its status', async () => {
    // Review round 21 of #128: it took the new status, yet the sentence said
    // it did not.
    const kid = { ...task('kid'), parent_id: 'root' } as unknown as Task;
    updateTask
      .mockRejectedValueOnce(coreError(Facts.partlySaved('assignees', Facts.busy())))
      .mockRejectedValueOnce(coreError(Facts.partlySaved('assignees', Facts.busy())));
    const phoneModule = (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as {
      setTaskStatusTo: (task: Task, status: string, list: undefined, all: Task[]) => Promise<Task[]>;
      checkOffErrorMessage: (err: unknown, t: (key: string) => string) => Promise<string>;
    };
    const failure = await phoneModule
      .setTaskStatusTo(task('root'), 'completed', undefined, [task('root'), kid])
      .then(() => null, (err: unknown) => err);
    const said = await phoneModule.checkOffErrorMessage(failure, (key) => key);
    expect(said).toContain('dialogs.event.writeError.partlySaved');
    expect(said).not.toContain('dialogs.task.subtasks.familyNotAll');
  });

  it('names the refusal and that a relative may have changed when its answer was lost (TODO B14)', async () => {
    // As on the desktop: the checked task turned down, a relative's answer
    // lost. The relative may have taken the status, so never "nothing was
    // changed", and the refusal is said with it.
    const kid = { ...task('kid'), parent_id: 'root' } as unknown as Task;
    updateTask
      .mockRejectedValueOnce({ code: 'forbidden', message: 'no access' })
      .mockRejectedValueOnce({ code: 'network', message: 'connection reset' });
    const phoneModule = (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as {
      setTaskStatusTo: (task: Task, status: string, list: undefined, all: Task[]) => Promise<Task[]>;
      checkOffErrorMessage: (err: unknown, t: (key: string) => string) => Promise<string>;
    };
    const failure = await phoneModule
      .setTaskStatusTo(task('root'), 'completed', undefined, [task('root'), kid])
      .then(() => null, (err: unknown) => err);
    expect(refusedBesideMayStand((failure as { task: unknown }).task)?.step).toBe('cascade');
    const said = await phoneModule.checkOffErrorMessage(failure, (key) => key);
    expect(said).toContain('dialogs.event.writeError.refusedBesideMayStand.family');
    expect(said).not.toContain('dialogs.event.writeError.forbidden');
  });
});

describe('the phone editor cascade after a list change', () => {
  it('writes each moved subtask as the move returned it', async () => {
    // Review round 20 of #128: written under the id the move deleted, it
    // failed on every external list.
    const kid = { ...task('kid'), parent_id: 'root' } as unknown as Task;
    const movedKid = { ...kid, id: 'kid-new', list_id: 'L2' } as unknown as Task;
    updateTask.mockResolvedValue({});
    const phoneModule = (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as {
      cascadeEditorStatus: (
        taskId: string,
        status: string,
        listId: string,
        list: undefined,
        snapshot: Task[],
        since: Map<string, Task>,
      ) => Promise<Task[]>;
    };
    await phoneModule.cascadeEditorStatus(
      'root',
      'completed',
      'L2',
      undefined,
      [{ ...task('root'), status: 'completed' } as Task, kid],
      new Map([['kid', movedKid]]),
    );
    expect(updateTask).toHaveBeenCalledTimes(1);
    expect(updateTask.mock.calls[0][0]).toMatchObject({ id: 'kid-new', list_id: 'L2' });
  });
});

describe('who you are on a phone press (G14)', () => {
  it('asks once per list for all the writes of a press, and again on the next', async () => {
    updateTask.mockResolvedValue({});
    await applyStatusWrites(WRITES, SNAPSHOT, true);
    expect(updateTask).toHaveBeenCalledTimes(2);
    expect(pressMe.mock.calls).toEqual([['L1']]);
    await applyStatusWrites(WRITES, SNAPSHOT, true);
    expect(pressMe.mock.calls).toEqual([['L1'], ['L1']]);
  });

  it('asks once for a check-off of a task and its family', async () => {
    BEHAVIOUR.autoSelfAssign = true;
    updateTask.mockResolvedValue({});
    const kid = { ...task('kid'), parent_id: 'root' } as unknown as Task;
    const phoneModule = (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as {
      setTaskStatusTo: (task: Task, status: string, list: undefined, all: Task[]) => Promise<Task[]>;
    };
    await phoneModule.setTaskStatusTo(task('root'), 'completed', undefined, [task('root'), kid]);
    expect(updateTask).toHaveBeenCalledTimes(2);
    expect(pressMe.mock.calls).toEqual([['L1']]);
  });

  it('asks the family after a save that stood in part with the save’s own reader', async () => {
    BEHAVIOUR.autoSelfAssign = true;
    updateTask.mockResolvedValue({});
    const kid = { ...task('kid'), parent_id: 'root' } as unknown as Task;
    const phoneModule = (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as {
      followEditorStatus: (
        taskId: string,
        status: string,
        listId: string,
        list: undefined,
        snapshot: Task[],
        kept: Task[],
        myPerson: (listId: string) => Promise<null>,
      ) => Promise<unknown[]>;
    };
    const myPerson = vi.fn(async (_listId: string) => null);
    await phoneModule.followEditorStatus(
      'root',
      'completed',
      'L1',
      undefined,
      [{ ...task('root'), status: 'completed' } as Task, kid],
      [],
      myPerson,
    );
    expect(updateTask).toHaveBeenCalledTimes(1);
    expect(myPerson.mock.calls).toEqual([['L1']]);
    expect(pressMe).not.toHaveBeenCalled();
  });

  it('recomputes a parent after the editor’s subtasks with the save’s reader', async () => {
    BEHAVIOUR.autoSelfAssign = true;
    updateTask.mockResolvedValue({});
    const kid = { ...task('kid'), parent_id: 'root', status: 'completed' } as unknown as Task;
    const phoneModule = (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as {
      recomputeAncestors: (
        parentId: string,
        snapshot: Task[],
        myPerson: (listId: string) => Promise<null>,
      ) => Promise<Task[]>;
    };
    const myPerson = vi.fn(async (_listId: string) => null);
    await phoneModule.recomputeAncestors('root', [task('root'), kid], myPerson);
    expect(updateTask).toHaveBeenCalledTimes(1);
    expect(myPerson.mock.calls).toEqual([['L1']]);
    expect(pressMe).not.toHaveBeenCalled();
  });
});

describe('a phone check-off that waits', () => {
  type Module = {
    applyTaskToggle: (
      task: Task,
      list: undefined,
      all: Task[],
      how?: { unattended: boolean },
    ) => Promise<{ status: string; saved: Task[] } | null>;
    checkOffAnnounce: (
      t: (key: string, values?: Record<string, unknown>) => string,
      done: { status: string; saved: Task[] },
      title: string,
    ) => Promise<string>;
    setTaskStatusTo: (task: Task, status: string, list: undefined, all: Task[]) => Promise<Task[]>;
    checkOffErrorMessage: (err: unknown, t: (key: string) => string) => Promise<string>;
  };
  const phone = async () => (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as Module;
  const key = (name: string) => name;
  const waiting = (row: Task) => ({ ...row, pending: 'not_sent' }) as Task;

  it('may wait, says what the edit was made from, and is announced as waiting', async () => {
    const root = task('root');
    updateTask.mockImplementation(async (row: Task) => waiting(row));
    const phoneModule = await phone();
    const done = await phoneModule.applyTaskToggle(root, undefined, [root]);
    expect(updateTask.mock.calls[0][1]).toEqual({
      before: root,
      mayWait: true,
      unattended: false,
    });
    expect(done?.status).toBe('completed');
    expect(await phoneModule.checkOffAnnounce(key, done!, 'root')).toBe(
      'mobile.completed pendingChanges.saved.one',
    );
  });

  it('says of each save that nobody stands next to it, where that is so', async () => {
    const kid = { ...task('kid'), parent_id: 'root' } as unknown as Task;
    updateTask.mockImplementation(async (row: Task) => row);
    const all = [task('root'), kid];
    await (await phone()).applyTaskToggle(all[0], undefined, all, { unattended: true });
    const saves = updateTask.mock.calls.map(([, save]) => (save as TaskSave).unattended);
    expect(saves).toEqual([true, true]);
  });

  it('says what of the family waits after the failure of another', async () => {
    const kid = { ...task('kid'), parent_id: 'root' } as unknown as Task;
    updateTask.mockRejectedValueOnce(BUSY).mockImplementation(async (row: Task) => waiting(row));
    const phoneModule = await phone();
    const failure = await phoneModule
      .setTaskStatusTo(task('root'), 'completed', undefined, [task('root'), kid])
      .then(() => null, (err: unknown) => err);
    expect(await phoneModule.checkOffErrorMessage(failure, key)).toMatch(
      /partlySaved.* pendingChanges\.saved\.many$/,
    );
  });

  it('keeps nothing of the family for later once the task itself did not change', async () => {
    const kid = { ...task('kid'), parent_id: 'root' } as unknown as Task;
    const phoneModule = await phone();
    const press = () =>
      phoneModule
        .setTaskStatusTo(task('root'), 'completed', undefined, [task('root'), kid])
        .then(() => null, (err: unknown) => err);
    const kept = () => updateTask.mock.calls.map(([, save]) => (save as TaskSave).mayWait);
    updateTask.mockImplementation(async (row: Task) => row).mockRejectedValueOnce(BUSY);
    await press();
    expect(kept()).toEqual([true, false]);
    updateTask.mockClear();
    // Its status stands there all the same: the family follows it.
    updateTask.mockRejectedValueOnce(coreError(Facts.partlySaved('assignees', Facts.busy())));
    await press();
    expect(kept()).toEqual([true, true]);
  });

  it('keeps nothing above one of the family that did not follow', async () => {
    // The parent was turned away and nothing of it waits. The one above it
    // must not be done later while it still stands.
    const top = task('top');
    const mid = { ...task('mid'), parent_id: 'top' } as unknown as Task;
    const low = { ...task('low'), parent_id: 'mid' } as unknown as Task;
    const phoneModule = await phone();
    updateTask
      .mockImplementation(async (row: Task) => row)
      .mockImplementationOnce(async (row: Task) => waiting(row))
      .mockRejectedValueOnce(BUSY);
    await phoneModule
      .setTaskStatusTo(low, 'completed', undefined, [top, mid, low])
      .then(() => null, (err: unknown) => err);
    const sent = updateTask.mock.calls.map(([row, save]) => [
      (row as Task).id,
      (save as TaskSave).mayWait,
    ]);
    expect(sent).toEqual([
      ['low', true],
      ['mid', true],
      ['top', false],
    ]);
  });

  it('does nothing on a second tap before the first is through', async () => {
    // The bridge starts the second only once the first has ended: a repeating
    // task would be done for its next turn too.
    const root = task('root');
    let answer = (_row: Task) => {};
    updateTask.mockImplementationOnce(
      () => new Promise<Task>((resolve) => (answer = resolve)),
    );
    const phoneModule = await phone();
    const first = phoneModule.applyTaskToggle(root, undefined, [root]);
    expect(await phoneModule.applyTaskToggle(root, undefined, [root])).toBeNull();
    await vi.waitFor(() => expect(updateTask).toHaveBeenCalledTimes(1));
    answer(root);
    expect((await first)?.status).toBe('completed');
    // Once it is through, or has failed, a tap counts again.
    updateTask.mockRejectedValueOnce(BUSY);
    await expect(phoneModule.applyTaskToggle(root, undefined, [root])).rejects.toBeTruthy();
    updateTask.mockResolvedValue(root);
    expect(await phoneModule.applyTaskToggle(root, undefined, [root])).not.toBeNull();
  });
});

describe('a phone deletion of a subtask', () => {
  type Remove = (
    task: Task,
    family: Task[],
    gone: () => void,
  ) => Promise<{ shown: Task | null; above: Task[] }>;
  const remove: Remove = async (...args) => {
    const phoneModule = (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as {
      deleteTaskOfFamily: Remove;
    };
    return phoneModule.deleteTaskOfFamily(...args);
  };
  const kid = (id: string, status = 'open') =>
    ({ ...task(id), parent_id: 'root', status }) as unknown as Task;

  it('waits only where no parent is done with it (F10)', async () => {
    const gone = vi.fn();
    // One open subtask is left: the parent stays as it is.
    const shown = { ...kid('k1'), pending: 'deleting' } as Task;
    deleteTask.mockResolvedValueOnce(shown);
    expect(await remove(kid('k1'), [task('root'), kid('k1'), kid('k2')], gone)).toEqual({
      shown,
      above: [],
    });
    expect(deleteTask.mock.calls[0][1]).toEqual({ mayWait: true });
    expect(gone).not.toHaveBeenCalled();
    expect(updateTask).not.toHaveBeenCalled();

    // The last open one goes: the parent is done with it, once it is gone.
    deleteTask.mockResolvedValueOnce(null);
    updateTask.mockImplementation(async (row: Task) => row);
    const family = [task('root'), kid('k1'), kid('k2', 'completed')];
    const { above } = await remove(kid('k1'), family, gone);
    expect(deleteTask.mock.calls[1][1]).toEqual({ mayWait: false });
    expect(gone).toHaveBeenCalledTimes(1);
    expect(above).toEqual([expect.objectContaining({ id: 'root', status: 'completed' })]);
  });

  it('waits where the parent would only be under way', async () => {
    // A provider that keeps no "in progress" shows such a parent as open for
    // good: a deletion there could never wait.
    const shown = { ...kid('k1'), pending: 'deleting' } as Task;
    deleteTask.mockResolvedValueOnce(shown);
    updateTask.mockImplementation(async (row: Task) => row);
    const family = [task('root'), kid('k1'), kid('k2'), kid('k3', 'completed')];
    expect(await remove(kid('k1'), family, vi.fn())).toEqual({
      shown,
      above: [expect.objectContaining({ id: 'root', status: 'in_progress' })],
    });
    expect(deleteTask.mock.calls[0][1]).toEqual({ mayWait: true });
  });

  it('lets the parent follow at once where the deletion waits', async () => {
    // Nothing would do it once the deletion has arrived.
    const shown = { ...kid('k1', 'in_progress'), pending: 'deleting' } as Task;
    deleteTask.mockResolvedValueOnce(shown);
    updateTask.mockImplementation(async (row: Task) => ({ ...row, pending: 'not_sent' }) as Task);
    const root = { ...task('root'), status: 'in_progress' } as unknown as Task;
    const gone = vi.fn();
    const { above } = await remove(kid('k1', 'in_progress'), [root, kid('k1'), kid('k2')], gone);
    expect(deleteTask.mock.calls[0][1]).toEqual({ mayWait: true });
    expect(above).toEqual([
      expect.objectContaining({ id: 'root', status: 'open', pending: 'not_sent' }),
    ]);
    expect(gone).not.toHaveBeenCalled();
  });

  it('says a parent that did not follow as a later step', async () => {
    deleteTask.mockResolvedValueOnce(null);
    updateTask.mockRejectedValueOnce(BUSY);
    const gone = vi.fn();
    const failure = await rejectionOf(
      remove(kid('k1'), [task('root'), kid('k1'), kid('k2', 'completed')], gone),
    );
    expect(gone).toHaveBeenCalledTimes(1);
    expect(failure).toEqual(rejected(Facts.partlySaved('cascade', Facts.busy())));
  });
});
