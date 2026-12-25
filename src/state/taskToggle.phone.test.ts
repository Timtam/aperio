import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { StatusChanged, StatusPress, Task } from '@aperio/shared';
import { Facts, coreError } from '../testing/coreErrors';
import { statusTaken } from '../testing/taskStatus';

/**
 * A status pressed on the phone. The phone has no test runner of its own, so
 * its module runs here.
 */

const { changeTaskStatus, pendingChanges } = vi.hoisted(() => ({
  changeTaskStatus: vi.fn(),
  pendingChanges: vi.fn(async () => ({ accounts: [], changes: [] })),
}));
vi.mock('../../mobile/src/api/client', () => ({ changeTaskStatus }));
vi.mock('../../mobile/src/api/accounts', () => ({ listAccounts: async () => [] }));
vi.mock('../../mobile/src/api/pendingChanges', () => ({ pendingChanges }));
vi.mock('../../mobile/src/api/logs', () => ({ logLine: async () => undefined }));

/** Through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_TASK_TOGGLE = '../../mobile/src/state/taskToggle';

const task = (id: string) =>
  ({ id, list_id: 'L1', title: id, status: 'open', assignees: [] }) as unknown as Task;
const BUSY = coreError(Facts.busy());

// Braces: a function returned from beforeEach runs as its teardown.
beforeEach(() => {
  changeTaskStatus.mockReset();
  pendingChanges.mockClear();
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
