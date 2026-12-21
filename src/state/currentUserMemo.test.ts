import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  BUSY_ANSWER_STANDS_MS,
  currentUserMemo,
  currentUsersByList,
  sameCurrentUsers,
} from '@aperio/shared';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * The shared memo of your own person per task list (stage 1b-1b-5a, review
 * round 2 of #347). Aperio's own reads wait on a waiting account with nothing
 * noted, so the host answers busy; what the user presses or opens asks (G14).
 */

const ME = { id: '7', name: 'Toni', email: null };
const BUSY = coreError(Facts.busy());

let clock = 0;
const now = () => clock;

beforeEach(() => {
  clock = 1_000;
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe('Aperio’s own read (forList)', () => {
  it('asks once as its own read and keeps the answer for the session', async () => {
    const ask = vi.fn().mockResolvedValue(ME);
    const memo = currentUserMemo(ask, now);
    expect(await memo.forList('L')).toEqual(ME);
    expect(await memo.forList('L')).toEqual(ME);
    expect(ask.mock.calls).toEqual([['L', false]]);
  });

  it('keeps any other failure as nobody for the session', async () => {
    const ask = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValue(ME);
    const memo = currentUserMemo(ask, now);
    expect(await memo.forList('L')).toBeNull();
    clock += BUSY_ANSWER_STANDS_MS * 10;
    expect(await memo.forList('L')).toBeNull();
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it('keeps a busy answer a minute, then asks again and tells the views', async () => {
    const ask = vi.fn().mockRejectedValueOnce(BUSY).mockResolvedValue(ME);
    const memo = currentUserMemo(ask, now);
    const told = vi.fn();
    memo.subscribe(told);
    expect(await memo.forList('L')).toBeNull();
    clock += BUSY_ANSWER_STANDS_MS - 1;
    expect(await memo.forList('L')).toBeNull();
    expect(ask).toHaveBeenCalledTimes(1);
    expect(told).not.toHaveBeenCalled();
    vi.advanceTimersByTime(BUSY_ANSWER_STANDS_MS);
    expect(told).toHaveBeenCalledWith('L');
    clock += 1;
    expect(await memo.forList('L')).toEqual(ME);
    expect(ask.mock.calls).toEqual([
      ['L', false],
      ['L', false],
    ]);
  });
});

describe('a press (forPress)', () => {
  it('takes the person the views know without asking', async () => {
    const ask = vi.fn().mockResolvedValue(ME);
    const memo = currentUserMemo(ask, now);
    await memo.forList('L');
    expect(await memo.forPress('L')).toEqual(ME);
    expect(ask.mock.calls).toEqual([['L', false]]);
  });

  it('asks as the user’s own act where nobody is known, and tells the views', async () => {
    const ask = vi
      .fn()
      .mockImplementation((_: string, opened: boolean) =>
        opened ? Promise.resolve(ME) : Promise.reject(BUSY),
      );
    const memo = currentUserMemo(ask, now);
    const told = vi.fn();
    memo.subscribe(told);
    expect(await memo.forList('L')).toBeNull();
    expect(await memo.forPress('L')).toEqual(ME);
    expect(ask.mock.calls).toEqual([
      ['L', false],
      ['L', true],
    ]);
    expect(told).toHaveBeenCalledWith('L');
    // The views now take the person the press found, without asking.
    expect(await memo.forList('L')).toEqual(ME);
    expect(ask).toHaveBeenCalledTimes(2);
  });

  it('asks where the views never asked, and never rejects', async () => {
    const ask = vi.fn().mockRejectedValue(BUSY);
    const memo = currentUserMemo(ask, now);
    expect(await memo.forPress('L')).toBeNull();
    expect(ask.mock.calls).toEqual([['L', true]]);
  });
});

describe('a dialog the user opened (forOpened)', () => {
  it('asks every time as the user’s own act and keeps what it finds', async () => {
    const ask = vi.fn().mockResolvedValue(ME);
    const memo = currentUserMemo(ask, now);
    await memo.forOpened('L');
    await memo.forOpened('L');
    expect(ask.mock.calls).toEqual([
      ['L', true],
      ['L', true],
    ]);
    expect(await memo.forList('L')).toEqual(ME);
    expect(ask).toHaveBeenCalledTimes(2);
  });

  it('rejects as the host did, keeping nothing', async () => {
    const ask = vi.fn().mockRejectedValueOnce(BUSY).mockResolvedValue(null);
    const memo = currentUserMemo(ask, now);
    await expect(memo.forOpened('L')).rejects.toBe(BUSY);
    expect(await memo.forList('L')).toBeNull();
    expect(ask.mock.calls).toEqual([
      ['L', true],
      ['L', false],
    ]);
  });
});

describe('the views’ map', () => {
  it('reads each list once and tells an unchanged map from a changed one', async () => {
    const ask = vi.fn().mockImplementation((id: string) => Promise.resolve(id === 'A' ? ME : null));
    const memo = currentUserMemo(ask, now);
    const map = await currentUsersByList(memo, ['A', 'B']);
    expect(map).toEqual({ A: ME, B: null });
    expect(sameCurrentUsers(map, { A: { ...ME }, B: null })).toBe(true);
    expect(sameCurrentUsers(map, { A: null, B: null })).toBe(false);
    expect(sameCurrentUsers(map, { A: ME })).toBe(false);
    expect(sameCurrentUsers({ A: ME }, { B: ME })).toBe(false);
  });
});
