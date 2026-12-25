import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
const announce = vi.fn();
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
const invalidateData = vi.fn();
vi.mock('./dialogStateContext', () => ({ useDialogState: () => ({ invalidateData }) }));
vi.mock('../intl/taskDay', () => ({ todayIsoKey: () => '2026-12-25' }));

import { invoke } from '@tauri-apps/api/core';
import { useTaskStatusActions } from './useTaskStatusToggle';
import { coreError, Facts } from '../testing/coreErrors';
import { aTask } from '../testing/pendingChanges';
import { statusAsked, statusNotTaken, statusTaken } from '../testing/taskStatus';

/**
 * A status pressed on the desktop is one request to the core; what it says is
 * tested in `taskStatusChange.test.ts`.
 */

const TASK = aTask({ id: 'root', title: 'Umzug' });
const KID = aTask({ id: 'kid', title: 'Kartons', parent_id: 'root', status: 'completed' });
const actions = () => renderHook(() => useTaskStatusActions()).result.current;

beforeEach(() => {
  announce.mockClear();
  invalidateData.mockClear();
  vi.mocked(invoke).mockReset();
});

describe('useTaskStatusActions', () => {
  it('asks the core where a press leads, and says what became of it', async () => {
    vi.mocked(invoke).mockResolvedValue(statusTaken(TASK, 'completed', { saved: [KID] }));
    const { toggle } = actions();
    await act(() => toggle(TASK));
    expect(vi.mocked(invoke).mock.calls.map(([command]) => command)).toEqual([
      'change_task_status',
    ]);
    const asked = statusAsked(vi.mocked(invoke).mock.calls[0][1]);
    expect(asked).toEqual({ task: TASK, status: undefined, today: '2026-12-25' });
    expect(announce.mock.calls).toEqual([
      ['Aufgabe „Umzug" als erledigt markiert. Eine weitere Aufgabe wurde mit aktualisiert.'],
    ]);
    expect(invalidateData).toHaveBeenCalledTimes(1);
  });

  it('names the status chosen outright, and asks nothing where the task has it', async () => {
    vi.mocked(invoke).mockResolvedValue(statusTaken(TASK, 'cancelled'));
    const { set } = actions();
    let stands: boolean | undefined;
    await act(async () => void (stands = await set(TASK, 'cancelled')));
    expect(stands).toBe(true);
    expect(statusAsked(vi.mocked(invoke).mock.calls[0][1]).status).toBe('cancelled');
    vi.mocked(invoke).mockClear();
    await act(async () => void (stands = await set(TASK, 'open')));
    expect(stands).toBe(true);
    expect(invoke).not.toHaveBeenCalled();
  });

  it('reads the rows again before it says a failure, however it came', async () => {
    const { set } = actions();
    const failed = [
      () => vi.mocked(invoke).mockResolvedValueOnce(statusNotTaken('completed', Facts.busy())),
      () => vi.mocked(invoke).mockRejectedValueOnce(coreError(Facts.busy())),
    ];
    for (const answer of failed) {
      announce.mockClear();
      invalidateData.mockClear();
      answer();
      let stands: boolean | undefined;
      await act(async () => void (stands = await set(TASK, 'completed')));
      expect(stands).toBe(false);
      expect(invalidateData).toHaveBeenCalledTimes(1);
      expect(announce).toHaveBeenCalledTimes(1);
      expect(announce.mock.calls[0][0]).toMatch(/konnte nicht geändert werden: .*ausgelastet/);
      expect(announce.mock.calls[0][0]).not.toContain('[object Object]');
    }
  });

  it('hands what it says to the surface that says where it shows', async () => {
    const { set } = actions();
    const say = { done: vi.fn(), failed: vi.fn() };
    vi.mocked(invoke).mockResolvedValueOnce(
      statusTaken(TASK, 'completed', { failures: [Facts.busy()] }),
    );
    let stands: boolean | undefined;
    await act(async () => void (stands = await set(TASK, 'completed', say)));
    // The task itself is done, but not all that belongs to it.
    expect(stands).toBe(true);
    expect(say.failed).toHaveBeenCalledTimes(1);
    expect(say.done).not.toHaveBeenCalled();
    vi.mocked(invoke).mockResolvedValueOnce(statusTaken(TASK, 'completed'));
    await act(async () => void (await set(TASK, 'completed', say)));
    expect(say.done).toHaveBeenCalledTimes(1);
    expect(announce).not.toHaveBeenCalled();
  });
});
