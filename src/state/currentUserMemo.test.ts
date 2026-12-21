import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  BUSY_ANSWER_STANDS_AT_MOST_MS,
  BUSY_ANSWER_STANDS_MS,
  currentUserMemo,
  currentUsersByList,
  sameCurrentUsers,
} from '@aperio/shared';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * The shared memo of your own person per task list (stage 1b-1b-5a, review
 * rounds 2 and 3 of #347). Aperio's own reads wait on a waiting account with
 * nothing noted, so the host answers busy; what the user presses or opens
 * asks (G14).
 */

const ME = { id: '7', name: 'Toni', email: null };
const BUSY = coreError(Facts.busy());
/** Answers busy to Aperio's own read, and `ME` to the user's own act. */
const askedOnlyByTheUser = () =>
  vi.fn((_: string, opened: boolean) => (opened ? Promise.resolve(ME) : Promise.reject(BUSY)));

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe('Aperio’s own read (forList)', () => {
  it('asks once as its own read and keeps the answer for the session', async () => {
    const ask = vi.fn().mockResolvedValue(ME);
    const memo = currentUserMemo(ask);
    expect(await memo.forList('L')).toEqual(ME);
    expect(await memo.forList('L')).toEqual(ME);
    expect(ask.mock.calls).toEqual([['L', false]]);
  });

  it('keeps any other failure as nobody for the session', async () => {
    const ask = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValue(ME);
    const memo = currentUserMemo(ask);
    expect(await memo.forList('L')).toBeNull();
    await vi.advanceTimersByTimeAsync(BUSY_ANSWER_STANDS_AT_MOST_MS * 2);
    expect(await memo.forList('L')).toBeNull();
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it('keeps a busy answer a minute, then tells the views, which ask again', async () => {
    const ask = vi.fn().mockRejectedValueOnce(BUSY).mockResolvedValue(ME);
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    expect(await memo.forList('L')).toBeNull();
    await vi.advanceTimersByTimeAsync(BUSY_ANSWER_STANDS_MS - 1);
    expect(await memo.forList('L')).toBeNull();
    expect(ask).toHaveBeenCalledTimes(1);
    expect(told).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(told).toHaveBeenCalledWith('L');
    expect(await memo.forList('L')).toEqual(ME);
    expect(ask.mock.calls).toEqual([
      ['L', false],
      ['L', false],
    ]);
  });

  it('doubles the wait for each busy answer in a row, up to an hour', async () => {
    const ask = vi.fn().mockRejectedValue(BUSY);
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    await memo.forList('L');
    const waits: number[] = [];
    let waited = 0;
    while (waits.length < 8) {
      await vi.advanceTimersByTimeAsync(BUSY_ANSWER_STANDS_MS);
      waited += BUSY_ANSWER_STANDS_MS;
      if (told.mock.calls.length > waits.length) {
        waits.push(waited / BUSY_ANSWER_STANDS_MS);
        waited = 0;
        await memo.forList('L');
      }
    }
    expect(waits).toEqual([1, 2, 4, 8, 16, 32, 60, 60]);
  });

  it('ends a busy answer by its timer, not by the clock', async () => {
    const ask = vi.fn().mockRejectedValueOnce(BUSY).mockResolvedValue(ME);
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    await memo.forList('L');
    // The clock is set back an hour during the minute.
    vi.setSystemTime(Date.now() - 60 * 60_000);
    await vi.advanceTimersByTimeAsync(BUSY_ANSWER_STANDS_MS);
    expect(told).toHaveBeenCalledWith('L');
    expect(await memo.forList('L')).toEqual(ME);
  });
});

describe('a press (forPress)', () => {
  it('takes the person the views know without asking', async () => {
    const ask = vi.fn().mockResolvedValue(ME);
    const memo = currentUserMemo(ask);
    await memo.forList('L');
    expect(await memo.forPress('L')).toEqual(ME);
    expect(ask.mock.calls).toEqual([['L', false]]);
  });

  it('asks as the user’s own act where nobody is known, and the views take it', async () => {
    const ask = askedOnlyByTheUser();
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    expect(await memo.forList('L')).toBeNull();
    expect(await memo.forPress('L')).toEqual(ME);
    expect(ask.mock.calls).toEqual([
      ['L', false],
      ['L', true],
    ]);
    expect(told).toHaveBeenCalledWith('L');
    expect(await memo.forList('L')).toEqual(ME);
    expect(ask).toHaveBeenCalledTimes(2);
  });

  it('asks once for every write of a press, and again only once the answer stood', async () => {
    const ask = vi.fn().mockRejectedValue(BUSY);
    const memo = currentUserMemo(ask);
    expect(await memo.forList('L')).toBeNull();
    for (let write = 0; write < 5; write += 1) expect(await memo.forPress('L')).toBeNull();
    expect(ask.mock.calls).toEqual([
      ['L', false],
      ['L', true],
    ]);
    // The press's busy answer is the second in a row: it stands two minutes.
    await vi.advanceTimersByTimeAsync(2 * BUSY_ANSWER_STANDS_MS);
    await memo.forPress('L');
    expect(ask).toHaveBeenCalledTimes(3);
  });

  it('does not ask a list the host said has nobody', async () => {
    const ask = vi.fn().mockResolvedValue(null);
    const memo = currentUserMemo(ask);
    await memo.forList('local');
    expect(await memo.forPress('local')).toBeNull();
    expect(await memo.forPress('local')).toBeNull();
    expect(ask.mock.calls).toEqual([['local', false]]);
  });

  it('asks where the views never asked, and never rejects', async () => {
    const ask = vi.fn().mockRejectedValue(BUSY);
    const memo = currentUserMemo(ask);
    expect(await memo.forPress('L')).toBeNull();
    expect(ask.mock.calls).toEqual([['L', true]]);
  });

  it('lets the account’s other lists ask again at once once it found the person', async () => {
    const ask = askedOnlyByTheUser();
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    await memo.forList('A');
    await memo.forList('B');
    await memo.forPress('A');
    expect(told).toHaveBeenCalledWith('B');
    ask.mockResolvedValue(ME);
    expect(await memo.forList('B')).toEqual(ME);
    expect(ask.mock.calls).toEqual([
      ['A', false],
      ['B', false],
      ['A', true],
      ['B', false],
    ]);
  });
});

describe('a dialog the user opened (forOpened)', () => {
  it('asks every time as the user’s own act and keeps what it finds', async () => {
    const ask = vi.fn().mockResolvedValue(ME);
    const memo = currentUserMemo(ask);
    await memo.forOpened('L');
    await memo.forOpened('L');
    expect(ask.mock.calls).toEqual([
      ['L', true],
      ['L', true],
    ]);
    expect(await memo.forList('L')).toEqual(ME);
    expect(ask).toHaveBeenCalledTimes(2);
  });

  it('answers a failure as nobody', async () => {
    const ask = vi.fn().mockRejectedValue(BUSY);
    const memo = currentUserMemo(ask);
    expect(await memo.forOpened('L')).toBeNull();
  });
});

describe('the views’ map', () => {
  it('reads each list once and tells an unchanged map from a changed one', async () => {
    const ask = vi.fn().mockImplementation((id: string) => Promise.resolve(id === 'A' ? ME : null));
    const memo = currentUserMemo(ask);
    const map = await currentUsersByList(memo, ['A', 'B']);
    expect(map).toEqual({ A: ME, B: null });
    expect(sameCurrentUsers(map, { A: { ...ME }, B: null })).toBe(true);
    expect(sameCurrentUsers(map, { A: null, B: null })).toBe(false);
    expect(sameCurrentUsers(map, { A: ME })).toBe(false);
    expect(sameCurrentUsers({ A: ME }, { B: ME })).toBe(false);
  });
});
