import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  BUSY_ANSWER_STANDS_AT_MOST_MS,
  BUSY_ANSWER_STANDS_MS,
  currentUserMemo,
  currentUsersByList,
  notePersonFound,
  oncePerPress,
  sameCurrentUsers,
} from '@aperio/shared';
import { Facts, coreError } from '../testing/coreErrors';
import { written } from '../testing/taskStatus';

/**
 * The shared memo of your own person per task list (stage 1b-1b-5a, review
 * rounds 2 to 4 of #347). Aperio's own reads wait on a waiting account with
 * nothing noted, so the host answers busy; what the user presses or opens
 * asks (G14).
 */

const ME = { id: '7', name: 'Toni', email: null };
const BUSY = coreError(Facts.busy());
const OFFLINE = new Error('offline');
/** Answers busy to Aperio's own read, and `ME` to the user's own act, as a
 *  new object each time, as the host's answers are. */
const askedOnlyByTheUser = () =>
  vi.fn((_: string, opened: boolean) =>
    opened ? Promise.resolve({ ...ME }) : Promise.reject(BUSY),
  );

/** The minutes after which `told` first hears of `listId`, up to an hour. */
async function minutesUntilTold(told: ReturnType<typeof vi.fn>, listId: string): Promise<number> {
  told.mockClear();
  for (let minute = 1; minute <= 60; minute += 1) {
    await vi.advanceTimersByTimeAsync(BUSY_ANSWER_STANDS_MS);
    if (told.mock.calls.some(([id]) => id === listId)) return minute;
  }
  return Infinity;
}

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

  it('keeps any other failure as nobody, until the user’s own act finds a person', async () => {
    const ask = vi.fn().mockRejectedValueOnce(OFFLINE).mockResolvedValue(ME);
    const memo = currentUserMemo(ask);
    expect(await memo.forList('L')).toBeNull();
    await vi.advanceTimersByTimeAsync(BUSY_ANSWER_STANDS_AT_MOST_MS * 2);
    expect(await memo.forList('L')).toBeNull();
    expect(ask).toHaveBeenCalledTimes(1);
    await memo.forOpened('M');
    expect(await memo.forList('L')).toEqual(ME);
    expect(ask.mock.calls).toEqual([
      ['L', false],
      ['M', true],
      ['L', false],
    ]);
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

  it('starts at a minute again after a busy run ended in another answer', async () => {
    const ask = askedOnlyByTheUser();
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    await memo.forList('L');
    expect(await minutesUntilTold(told, 'L')).toBe(1);
    await memo.forList('L');
    expect(await minutesUntilTold(told, 'L')).toBe(2);
    // The run ends in a failure; a person found elsewhere brings a new read.
    ask.mockImplementationOnce(() => Promise.reject(OFFLINE));
    await memo.forList('L');
    await memo.forOpened('M');
    await memo.forList('L');
    expect(await minutesUntilTold(told, 'L')).toBe(1);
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

  it('keeps the timer of a busy answer quiet once an answer replaced it', async () => {
    const ask = askedOnlyByTheUser();
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    await memo.forList('L');
    await memo.forOpened('L');
    told.mockClear();
    await vi.advanceTimersByTimeAsync(BUSY_ANSWER_STANDS_AT_MOST_MS);
    expect(told).not.toHaveBeenCalled();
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

  it('asks on every press while nobody is known; a failure leaves the views’ wait', async () => {
    const ask = vi
      .fn()
      .mockRejectedValueOnce(BUSY)
      .mockRejectedValueOnce(OFFLINE)
      .mockRejectedValueOnce(BUSY)
      .mockResolvedValue(ME);
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    expect(await memo.forList('L')).toBeNull();
    expect(await memo.forPress('L')).toBeNull();
    expect(await memo.forPress('L')).toBeNull();
    expect(ask.mock.calls).toEqual([
      ['L', false],
      ['L', true],
      ['L', true],
    ]);
    // The views' busy answer still ends after its minute.
    await vi.advanceTimersByTimeAsync(BUSY_ANSWER_STANDS_MS);
    expect(told).toHaveBeenCalledWith('L');
    expect(await memo.forPress('L')).toEqual(ME);
  });

  it('asks once for all the writes of one press, and again on the next press', async () => {
    const ask = vi.fn().mockRejectedValue(BUSY);
    const memo = currentUserMemo(ask);
    const press = oncePerPress(memo.forPress);
    for (let write = 0; write < 5; write += 1) expect(await press('L')).toBeNull();
    expect(await press('M')).toBeNull();
    expect(ask.mock.calls).toEqual([
      ['L', true],
      ['M', true],
    ]);
    await oncePerPress(memo.forPress)('L');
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
    const ask = vi.fn().mockRejectedValueOnce(BUSY).mockRejectedValueOnce(OFFLINE);
    const memo = currentUserMemo(ask);
    expect(await memo.forPress('L')).toBeNull();
    expect(await memo.forPress('L')).toBeNull();
    expect(ask.mock.calls).toEqual([
      ['L', true],
      ['L', true],
    ]);
  });

  it('lets the lists that got none ask again once it found the person', async () => {
    const ask = vi.fn((id: string, opened: boolean) => {
      if (opened || id === 'C') return Promise.resolve(ME);
      return Promise.reject(id === 'F' ? OFFLINE : BUSY);
    });
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    await memo.forList('A');
    await memo.forList('B');
    await memo.forList('C');
    await memo.forList('F');
    let finish: (user: typeof ME) => void = () => {};
    ask.mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)));
    const underWay = memo.forList('W');
    await memo.forPress('A');
    expect(told.mock.calls.map(([id]) => id).sort()).toEqual(['A', 'B', 'F']);
    ask.mockImplementation(() => Promise.resolve(ME));
    expect(await memo.forList('B')).toEqual(ME);
    expect(await memo.forList('F')).toEqual(ME);
    expect(await memo.forList('C')).toEqual(ME);
    finish(ME);
    expect(await underWay).toEqual(ME);
    expect(await memo.forList('W')).toEqual(ME);
    expect(ask.mock.calls.filter(([id]) => id === 'C')).toHaveLength(1);
    expect(ask.mock.calls.filter(([id]) => id === 'W')).toHaveLength(1);
  });

  it('tells nobody else when the person it found was known already', async () => {
    const ask = askedOnlyByTheUser();
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    await memo.forOpened('A');
    await memo.forList('B');
    told.mockClear();
    await memo.forOpened('A');
    expect(told).not.toHaveBeenCalled();
    expect(await memo.forList('B')).toBeNull();
    expect(ask.mock.calls.filter(([id]) => id === 'B')).toHaveLength(1);
  });

  it('does not count a read a found person brought forward as one more busy answer', async () => {
    const ask = askedOnlyByTheUser();
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    await memo.forList('L');
    expect(await minutesUntilTold(told, 'L')).toBe(1);
    // The second busy answer in a row stands two minutes; a person found
    // meanwhile brings the next read forward, which stands two minutes too.
    await memo.forList('L');
    await memo.forPress('A');
    await memo.forList('L');
    expect(await minutesUntilTold(told, 'L')).toBe(2);
  });

  it('re-asks a read under way that ends busy or failed after a person was found', async () => {
    const ask = askedOnlyByTheUser();
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    let busy: (err: unknown) => void = () => {};
    let failed: (err: unknown) => void = () => {};
    ask.mockImplementationOnce(
      () =>
        new Promise((_, reject) => {
          busy = reject;
        }),
    );
    ask.mockImplementationOnce(
      () =>
        new Promise((_, reject) => {
          failed = reject;
        }),
    );
    const busyRead = memo.forList('B');
    const failedRead = memo.forList('F');
    await memo.forPress('A');
    told.mockClear();
    busy(BUSY);
    failed(OFFLINE);
    expect(await busyRead).toBeNull();
    expect(await failedRead).toBeNull();
    expect(told.mock.calls.map(([id]) => id).sort()).toEqual(['B', 'F']);
    // The read it brought forward is not one more busy answer in a row: if
    // it comes back busy again, it stands a minute, as the first did.
    told.mockClear();
    expect(await memo.forList('B')).toBeNull();
    await vi.advanceTimersByTimeAsync(BUSY_ANSWER_STANDS_MS - 1);
    expect(told).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(told).toHaveBeenCalledWith('B');
    ask.mockImplementation(() => Promise.resolve({ ...ME }));
    expect(await memo.forList('B')).toEqual(ME);
    expect(await memo.forList('F')).toEqual(ME);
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
    const ask = vi.fn().mockRejectedValueOnce(BUSY).mockRejectedValueOnce(OFFLINE);
    const memo = currentUserMemo(ask);
    expect(await memo.forOpened('L')).toBeNull();
    expect(await memo.forOpened('L')).toBeNull();
  });

  it('keeps the person it knew when asking fails', async () => {
    const ask = vi.fn().mockResolvedValueOnce(ME).mockRejectedValueOnce(OFFLINE);
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    await memo.forList('L');
    expect(await memo.forOpened('L')).toEqual(ME);
    expect(await memo.forList('L')).toEqual(ME);
    expect(told).not.toHaveBeenCalled();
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

describe('a person the core found on the way (notePersonFound)', () => {
  it('has a list that answered busy asked again, and says so', async () => {
    const ask = vi.fn().mockRejectedValueOnce(BUSY).mockResolvedValue(ME);
    const memo = currentUserMemo(ask);
    const told = vi.fn();
    memo.subscribe(told);
    expect(await memo.forList('L1')).toBeNull();
    notePersonFound(written());
    expect(told).not.toHaveBeenCalled();
    expect(await memo.forList('L1')).toBeNull();
    expect(ask).toHaveBeenCalledTimes(1);

    notePersonFound(written({ person_found: true }));
    expect(told.mock.calls).toEqual([['L1']]);
    expect(await memo.forList('L1')).toEqual(ME);
    // As Aperio's own read: the core has asked in the user's name already.
    expect(ask.mock.calls).toEqual([
      ['L1', false],
      ['L1', false],
    ]);
  });
});
