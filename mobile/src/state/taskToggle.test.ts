import { expect, it, vi } from 'vitest';

import type { TaskActions, TaskTold } from '@aperio/shared';
import { aTask } from '@aperio/shared/testing/items';

/** * A press on a check box of the phone. */

vi.mock('../api/logs', () => ({ logLine: async () => undefined }));

it('counts a second tap as the first until that one is through', async () => {
  // The bridge starts the second only once the first has ended: a repeating task would be
  // done for its next turn too.
  const { checkOff } = await import('./taskToggle');
  const task = aTask({ id: 'root' });
  const told: TaskTold = { said: 'Erledigt.', stands: 'whole', task, toCreate: [] };
  let answer = (_told: TaskTold) => {};
  const press = vi.fn(() => new Promise<TaskTold>((resolve) => (answer = resolve)));
  const first = checkOff(task, { press }, 'widget');
  expect(await checkOff(task, { press })).toBeNull();
  expect(press.mock.calls).toEqual([[task, undefined, 'widget']]);
  answer(told);
  expect(await first).toEqual(told);
  const second = checkOff(task, { press });
  answer(told);
  expect(await second).toEqual(told);
});
