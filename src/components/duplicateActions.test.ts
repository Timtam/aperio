import { describe, expect, it, vi } from 'vitest';

import type { Task } from '../api/types';

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

import { duplicateTaskAndSay } from './duplicateActions';
import { Facts, coreError } from '../testing/coreErrors';
import { taskCopied } from '../testing/taskFamily';

describe('duplicateTaskAndSay (Ctrl+D on a task)', () => {
  const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values)}`;
  const TASK = { id: 't1', list_id: 'L1', title: 'Einkaufen', assignees: [] } as unknown as Task;

  it('says a busy provider in words, and reads the list again (273)', async () => {
    invokeMock.mockReset();
    invokeMock.mockRejectedValue(coreError(Facts.busy()));
    const announce = vi.fn();
    const invalidateData = vi.fn();
    // Resolves: a failure is said, never an unhandled rejection.
    await expect(duplicateTaskAndSay(TASK, { announce, invalidateData, t })).resolves.toBeUndefined();
    expect(announce).toHaveBeenCalledTimes(1);
    expect(announce.mock.calls[0][0]).toMatch(/^actions\.duplicateFailed /);
    expect(announce.mock.calls[0][0]).toContain('dialogs.event.writeError.reason.providerBusy');
    // A busy sentence always says to try later (decisions 272, 278).
    expect(announce.mock.calls[0][0]).toMatch(/ common\.tryAgainLater /);
    expect(invalidateData).toHaveBeenCalled();
  });

  it('says the copy when it lands', async () => {
    invokeMock.mockReset();
    invokeMock.mockImplementation((_command: string, args: unknown) =>
      Promise.resolve(taskCopied(args, 't2')),
    );
    const announce = vi.fn();
    await duplicateTaskAndSay(TASK, { announce, invalidateData: () => {}, t });
    expect(announce.mock.calls[0][0]).toMatch(/^actions\.duplicated /);
  });
});
