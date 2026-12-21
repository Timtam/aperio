import { beforeEach, describe, expect, it, vi } from 'vitest';

import { refusedBesideMayStand } from '@aperio/shared';
import type { StatusWrite, Task } from '@aperio/shared';
import { Facts, coreError, rejected, rejectionOf } from '../testing/coreErrors';

/**
 * The phone's status cascade (`applyStatusWrites`, the twin of the desktop's
 * `applyCascade`): every write is attempted, and where another write of the
 * cascade landed or may have, the failure it throws never says "nothing was
 * changed" (decision 277). The phone has no test runner of its own, so its module runs
 * here.
 */

const { updateTask, pressMe, BEHAVIOUR } = vi.hoisted(() => ({
  updateTask: vi.fn(),
  pressMe: vi.fn(async (_listId: string) => null),
  BEHAVIOUR: { autoSelfAssign: false },
}));
vi.mock('../../mobile/src/api/client', () => ({ updateTask }));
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
) => Promise<void>;
async function applyStatusWrites(...args: Parameters<ApplyStatusWrites>): Promise<void> {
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
      ) => Promise<unknown[]>;
    };
    const failures = await phoneModule.followEditorStatus(
      'root',
      'completed',
      'L1',
      undefined,
      family,
    );
    expect(failures).toEqual([BUSY]);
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
      setTaskStatusTo: (task: Task, status: string, list: undefined, all: Task[]) => Promise<number>;
      checkOffErrorMessage: (err: unknown, t: (key: string) => string) => string;
    };
    const failure = await phoneModule
      .setTaskStatusTo(task('root'), 'completed', undefined, [task('root'), kid])
      .then(() => null, (err: unknown) => err);
    const said = phoneModule.checkOffErrorMessage(failure, (key) => key);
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
      setTaskStatusTo: (task: Task, status: string, list: undefined, all: Task[]) => Promise<number>;
      checkOffErrorMessage: (err: unknown, t: (key: string) => string) => string;
    };
    const failure = await phoneModule
      .setTaskStatusTo(task('root'), 'completed', undefined, [task('root'), kid])
      .then(() => null, (err: unknown) => err);
    const said = phoneModule.checkOffErrorMessage(failure, (key) => key);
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
      setTaskStatusTo: (task: Task, status: string, list: undefined, all: Task[]) => Promise<number>;
      checkOffErrorMessage: (err: unknown, t: (key: string) => string) => string;
    };
    const failure = await phoneModule
      .setTaskStatusTo(task('root'), 'completed', undefined, [task('root'), kid])
      .then(() => null, (err: unknown) => err);
    expect(refusedBesideMayStand(failure)?.step).toBe('cascade');
    const said = phoneModule.checkOffErrorMessage(failure, (key) => key);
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
      ) => Promise<void>;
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
      setTaskStatusTo: (task: Task, status: string, list: undefined, all: Task[]) => Promise<number>;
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
      ) => Promise<void>;
    };
    const myPerson = vi.fn(async (_listId: string) => null);
    await phoneModule.recomputeAncestors('root', [task('root'), kid], myPerson);
    expect(updateTask).toHaveBeenCalledTimes(1);
    expect(myPerson.mock.calls).toEqual([['L1']]);
    expect(pressMe).not.toHaveBeenCalled();
  });
});
