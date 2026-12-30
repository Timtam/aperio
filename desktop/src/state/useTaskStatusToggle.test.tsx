import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
const announce = vi.fn();
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
const invalidateData = vi.fn();
vi.mock('./dialogStateContext', () => ({ useDialogState: () => ({ invalidateData }) }));

import { invoke } from '@tauri-apps/api/core';
import { useTaskStatusActions } from './useTaskStatusToggle';
import { aTask } from '@aperio/shared/testing/items';
import { askedFor, done } from '@aperio/shared/testing/taskActions';

/** A status pressed on the desktop is one call of the core, which says what became of it. */

const TASK = aTask({ id: 'root', title: 'Umzug' });
const actions = () => renderHook(() => useTaskStatusActions()).result.current;
const asked = () => vi.mocked(invoke).mock.calls.map(([, payload]) => askedFor(payload).change);

beforeEach(() => {
  announce.mockClear();
  invalidateData.mockClear();
  vi.mocked(invoke).mockReset();
});

describe('useTaskStatusActions', () => {
  it('says what became of a press on the check box, and reads again', async () => {
    vi.mocked(invoke).mockResolvedValue(done('„Umzug“ erledigt.', { task: TASK }));
    const { toggle } = actions();
    await act(() => toggle(TASK));
    expect(asked()).toEqual([expect.objectContaining({ task: TASK })]);
    expect(asked()[0]).not.toHaveProperty('status');
    expect(announce.mock.calls).toEqual([['„Umzug“ erledigt.']]);
    expect(invalidateData).toHaveBeenCalledTimes(1);
  });

  it('names the status chosen outright, and asks nothing where the task has it', async () => {
    vi.mocked(invoke).mockResolvedValue(done('„Umzug“ abgebrochen.', { task: TASK }));
    const { set } = actions();
    let stands: boolean | undefined;
    await act(async () => void (stands = await set(TASK, 'cancelled')));
    expect(stands).toBe(true);
    expect(asked()[0].status).toBe('cancelled');
    vi.mocked(invoke).mockClear();
    await act(async () => void (stands = await set(TASK, 'open')));
    expect(stands).toBe(true);
    expect(invoke).not.toHaveBeenCalled();
  });

  it('reads again after a failure too, and says to whom it is asked to', async () => {
    const { set } = actions();
    const say = { done: vi.fn(), failed: vi.fn() };
    const pressed = async (stands: 'whole' | 'partly' | 'nothing') => {
      vi.mocked(invoke).mockResolvedValueOnce(done(stands, { stands }));
      let has: boolean | undefined;
      await act(async () => void (has = await set(TASK, 'completed', say)));
      return has;
    };
    expect(await pressed('nothing')).toBe(false);
    // The task itself is done, but not all that belongs to it.
    expect(await pressed('partly')).toBe(true);
    expect(await pressed('whole')).toBe(true);
    expect(say.failed.mock.calls).toEqual([['nothing'], ['partly']]);
    expect(say.done.mock.calls).toEqual([['whole']]);
    expect(announce).not.toHaveBeenCalled();
    expect(invalidateData).toHaveBeenCalledTimes(3);
  });
});
