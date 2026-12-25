import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { StatusChanged, StatusPress, StatusWrite, Task } from '@aperio/shared';
import { Facts, coreError, rejected, rejectionOf } from '../testing/coreErrors';
import { statusTaken } from '../testing/taskStatus';

/**
 * A status pressed on the phone, and the editor's status cascade there
 * (`applyStatusWrites`): every write is attempted, and where another write of the
 * cascade landed or may have, the failure it throws never says "nothing was
 * changed" (decision 277). The phone has no test runner of its own, so its module runs
 * here.
 */

const { updateTask, changeTaskStatus, pendingChanges, pressMe, BEHAVIOUR } = vi.hoisted(() => ({
  updateTask: vi.fn(),
  changeTaskStatus: vi.fn(),
  pendingChanges: vi.fn(async () => ({ accounts: [], changes: [] })),
  pressMe: vi.fn(async (_listId: string) => null),
  BEHAVIOUR: { autoSelfAssign: false },
}));
vi.mock('../../mobile/src/api/client', () => ({ changeTaskStatus, updateTask }));
vi.mock('../../mobile/src/api/accounts', () => ({ listAccounts: async () => [] }));
vi.mock('../../mobile/src/api/pendingChanges', () => ({ pendingChanges }));
vi.mock('../../mobile/src/api/logs', () => ({ logLine: async () => undefined }));
vi.mock('../../mobile/src/state/currentUser', () => ({
  currentUserForPress: pressMe,
}));
vi.mock('../../mobile/src/state/taskBehaviour', () => ({
  canStoreInProgress: () => true,
  effectiveForList: () => ({ cascade: true, autoDate: false }),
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
  changeTaskStatus.mockReset();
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

describe('a status pressed on the phone', () => {
  type Module = {
    applyTaskToggle: (task: Task, how?: { by: string }) => Promise<StatusChanged> | null;
    checkOff: (task: Task, t: Translate) => Promise<StatusPress | null>;
    setTaskStatusTo: (
      task: Task,
      status: string,
      t: Translate,
      done?: string,
    ) => Promise<StatusPress>;
  };
  type Translate = (key: string, values?: Record<string, unknown>) => string;
  const phone = async () => (await import(/* @vite-ignore */ PHONE_TASK_TOGGLE)) as Module;
  const key = (name: string) => name;

  it('is one request to the core, which says where the press leads', async () => {
    const root = task('root');
    changeTaskStatus.mockResolvedValue(statusTaken(root, 'completed', { saved: [task('kid')] }));
    const pressed = await (await phone()).checkOff(root, key);
    expect(changeTaskStatus.mock.calls).toEqual([
      [{ task: root, today: expect.stringMatching(/^\d{4}-\d\d-\d\d$/), by: 'you' }],
    ]);
    expect(pressed).toMatchObject({ status: 'completed', stands: true, failed: false });
    expect(await pressed?.sentence()).toBe('mobile.completed views.tasks.cascadeSuffix');
  });

  it('says who pressed, where it was not in the app', async () => {
    changeTaskStatus.mockResolvedValue(statusTaken(task('root'), 'completed'));
    await (await phone()).applyTaskToggle(task('root'), { by: 'widget' });
    expect(changeTaskStatus.mock.calls[0][0]).toMatchObject({ by: 'widget' });
  });

  it('sets a status outright, in the words of the surface', async () => {
    changeTaskStatus.mockResolvedValue(statusTaken(task('root'), 'completed'));
    const { setTaskStatusTo } = await phone();
    const plain = await setTaskStatusTo(task('root'), 'completed', key);
    expect(changeTaskStatus.mock.calls[0][0]).toMatchObject({ status: 'completed' });
    expect(await plain.sentence()).toBe('mobile.completed');
    const own = await setTaskStatusTo(task('root'), 'completed', key, 'Tidied.');
    expect(await own.sentence()).toBe('Tidied.');
  });

  it('does nothing on a second tap before the first is through', async () => {
    // The bridge starts the second only once the first has ended: a repeating
    // task would be done for its next turn too.
    const root = task('root');
    let answer = (_changed: StatusChanged) => {};
    changeTaskStatus.mockImplementationOnce(
      () => new Promise<StatusChanged>((resolve) => (answer = resolve)),
    );
    const { applyTaskToggle, checkOff } = await phone();
    const first = applyTaskToggle(root);
    expect(applyTaskToggle(root)).toBeNull();
    expect(await checkOff(root, key)).toBeNull();
    expect(changeTaskStatus).toHaveBeenCalledTimes(1);
    answer(statusTaken(root, 'completed'));
    expect((await first)?.status).toBe('completed');
    // Once it is through, or has failed, a tap counts again.
    changeTaskStatus.mockRejectedValueOnce(BUSY);
    await expect(applyTaskToggle(root)).rejects.toBeTruthy();
    changeTaskStatus.mockResolvedValue(statusTaken(root, 'completed'));
    expect(await applyTaskToggle(root)).not.toBeNull();
  });
});
