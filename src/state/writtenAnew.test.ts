import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  type AnewEvent,
  anewLoss,
  type AnewReads,
  movesWithProvider,
  NOTHING_LOST,
  prepareAnew,
  prepareSavedMove,
  savedMoveKey,
  type SavedMoveForm,
  SeriesNotLoadedError,
  waitingWhenSlow,
  withReadExceptions,
  writeErrorOf,
} from '@aperio/shared';

import { Facts, coreError } from '../testing/coreErrors';

/**
 * An appointment written anew loses what the new one cannot carry: said before
 * anything is written, from the series read whole (Toni, 2026-12-22).
 */

/** Weekly from Monday, 1 June, 09:00 UTC, with the 15 June deleted. */
const SERIES = {
  id: 'e1',
  calendar_id: 'c1',
  title: 'Teamrunde',
  start: '2026-06-01T09:00:00.000Z',
  end: '2026-06-01T10:00:00.000Z',
  all_day: false,
  recurrence: {
    rrule: 'FREQ=WEEKLY;COUNT=10',
    exceptions: ['2026-06-08T09:00:00Z', '2026-06-15T09:00:00Z'],
  },
  tzid: 'Europe/Berlin',
  end_tzid: 'Europe/Berlin',
  attendees: [],
} as unknown as AnewEvent;
/** The 8 June, an hour later. */
const CHANGED = {
  ...SERIES,
  id: 'e1::rid::2026-06-08T09:00:00Z',
  start: '2026-06-08T10:00:00.000Z',
  end: '2026-06-08T11:00:00.000Z',
  recurrence: null,
} as unknown as AnewEvent;
const SINGLE = { ...SERIES, recurrence: null } as AnewEvent;
/** The 22 June as the views expand it. */
const OCCURRENCE = {
  ...SERIES,
  id: 'e1@2026-06-22T09:00:00.000Z',
  series_id: 'e1',
  occurrence_start: '2026-06-22T09:00:00.000Z',
  start: '2026-06-22T09:00:00.000Z',
  end: '2026-06-22T10:00:00.000Z',
} as unknown as AnewEvent;

const reads = {
  getEventById: vi.fn(),
  getWholeSeries: vi.fn(),
} satisfies AnewReads<AnewEvent>;
beforeEach(() => {
  reads.getEventById.mockReset().mockResolvedValue(SERIES);
  reads.getWholeSeries.mockReset().mockResolvedValue({ series: SERIES, rows: [CHANGED] });
});

/** An account that cancels a meeting for its guests whatever is asked. */
const ICLOUD = {
  account_id: 'acc-1',
  moves_events: true,
  supports_scheduling: true,
  always_notifies_attendees: true,
};
const MEETING = { ...SINGLE, attendees: ['ana@example.org'] } as AnewEvent;

describe('movesWithProvider', () => {
  const from = { account_id: 'acc-1', moves_events: true };

  it('is a move the account makes itself, of a meeting invited by file', () => {
    expect(movesWithProvider(true, from, { account_id: 'acc-1' })).toBe(true);
    // Invited by the provider: written anew, as the host does it today.
    expect(movesWithProvider(false, from, { account_id: 'acc-1' })).toBe(false);
    expect(movesWithProvider(true, from, { account_id: 'acc-2' })).toBe(false);
    // Google invites by file too, but moves nothing itself.
    expect(movesWithProvider(true, { ...from, moves_events: false }, { account_id: 'acc-1' })).toBe(false);
    // A row from a host that says nothing of it.
    expect(movesWithProvider(true, { account_id: 'acc-1' }, { account_id: 'acc-1' })).toBe(false);
    expect(movesWithProvider(true, { moves_events: true }, {})).toBe(false);
    expect(movesWithProvider(true, null, null)).toBe(false);
  });
});

describe('anewLoss', () => {
  it('names the guests only where a move cancels a standing meeting for them', () => {
    expect(anewLoss(MEETING, [], 'move', ICLOUD).guests).toBe(true);
    expect(anewLoss(MEETING, [], 'copy', ICLOUD).guests).toBe(false);
    expect(anewLoss(MEETING, [], 'duplicate', ICLOUD).guests).toBe(false);
    // They know already.
    expect(anewLoss({ ...MEETING, cancelled: true }, [], 'move', ICLOUD)).toEqual({
      ...NOTHING_LOST,
      cancelled: true,
    });
    // Nobody to tell, and a calendar that only offers it.
    expect(anewLoss(SINGLE, [], 'move', ICLOUD).guests).toBe(false);
    expect(
      anewLoss(MEETING, [], 'move', { ...ICLOUD, always_notifies_attendees: false }).guests,
    ).toBe(false);
  });

  it('names a guest who is invited to one changed occurrence alone', () => {
    const invited = { ...CHANGED, attendees: ['ana@example.org'] } as AnewEvent;
    expect(anewLoss(SERIES, [invited], 'move', ICLOUD).guests).toBe(true);
    expect(anewLoss(SERIES, [invited], 'copy', ICLOUD).guests).toBe(false);
    // Deleted there: the guest was told then.
    const deleted = { ...invited, cancelled: true } as AnewEvent;
    expect(anewLoss(SERIES, [deleted], 'move', ICLOUD).guests).toBe(false);
  });
});

describe('prepareAnew', () => {
  it('reads a move from the provider, a copy and a duplicate from what is there', async () => {
    const target = { account_id: 'acc-2' };
    for (const [mode, live] of [
      ['move', true],
      ['copy', false],
      ['duplicate', false],
    ] as const) {
      reads.getWholeSeries.mockClear();
      const ready = await prepareAnew(OCCURRENCE, { mode, target }, reads);
      expect(reads.getWholeSeries.mock.calls).toEqual([[SERIES, live]]);
      expect(ready.loss).toEqual({ ...NOTHING_LOST, series: true, changed: 1 });
      // The changed occurrence is no deletion of the new series.
      expect(ready.row.recurrence?.exceptions).toEqual(['2026-06-15T09:00:00Z']);
    }
  });

  it('writes the series as it was just read, not as it was opened', async () => {
    const now = { ...SERIES, title: 'Teamrunde (neu)', cancelled: true } as unknown as AnewEvent;
    reads.getWholeSeries.mockResolvedValue({ series: now, rows: [] });
    const ready = await prepareAnew(SERIES, { mode: 'move' }, reads);
    expect(ready.row).toMatchObject({ title: 'Teamrunde (neu)' });
    expect(ready.loss).toEqual({ ...NOTHING_LOST, series: true, cancelled: true });
  });

  it('reads nothing for a single appointment, and none whole for the account to move', async () => {
    const single = await prepareAnew(MEETING, { mode: 'move', source: ICLOUD }, reads);
    expect(single).toEqual({ row: MEETING, loss: { ...NOTHING_LOST, guests: true } });
    // Moved by its account: everything stays with it.
    const byFile = { ...SERIES, invites_by_file: true, cancelled: true } as AnewEvent;
    const as = { mode: 'move', source: ICLOUD, target: { account_id: 'acc-1' } } as const;
    expect(await prepareAnew(byFile, as, reads)).toEqual({ row: byFile, loss: NOTHING_LOST });
    expect(reads.getWholeSeries).not.toHaveBeenCalled();
    // A copy is written anew there, too.
    reads.getWholeSeries.mockResolvedValue({ series: byFile, rows: [CHANGED] });
    const copy = await prepareAnew(byFile, { ...as, mode: 'copy' }, reads);
    expect(copy.loss).toEqual({ ...NOTHING_LOST, series: true, cancelled: true, changed: 1 });
  });

  it('judges one occurrence by its own row', async () => {
    const off = { ...OCCURRENCE, cancelled: true } as AnewEvent;
    const ready = await prepareAnew(off, { mode: 'move', scope: 'occurrence' }, reads);
    // Written as a single: the sentence speaks of an event, not of a series.
    expect(ready.loss).toEqual({ ...NOTHING_LOST, cancelled: true });
    expect(reads.getWholeSeries).not.toHaveBeenCalled();
  });

  it('says a busy provider itself, and any other failure as a series not loaded', async () => {
    const busy = coreError(Facts.busy());
    reads.getWholeSeries.mockRejectedValue(busy);
    const told = await prepareAnew(SERIES, { mode: 'move' }, reads).catch((err: unknown) => err);
    expect(writeErrorOf(told)?.refusal).toBe('provider-busy');
    reads.getWholeSeries.mockRejectedValue({ code: 'network', message: 'offline' });
    await expect(prepareAnew(SERIES, { mode: 'copy' }, reads)).rejects.toBeInstanceOf(
      SeriesNotLoadedError,
    );
  });
});

describe("prepareSavedMove (an editor's save into another calendar)", () => {
  const into: SavedMoveForm = {
    scope: 'series',
    occurrenceIso: '2026-06-22T09:00:00.000Z',
    rrule: 'FREQ=WEEKLY;COUNT=10',
    ruleSetAt: null,
    zoneAnswered: false,
    byFile: false,
    sendInvitations: false,
    source: ICLOUD,
    target: { id: 'c2', account_id: 'acc-2' },
  };
  const key = savedMoveKey(into);

  it('reads the whole series from its provider, for the save to write from', async () => {
    const moved = await prepareSavedMove(OCCURRENCE, into, reads);
    expect(reads.getWholeSeries.mock.calls).toEqual([[SERIES, true]]);
    expect(moved.whole?.rows).toEqual([CHANGED]);
    expect(moved.loss).toEqual({ ...NOTHING_LOST, series: true, changed: 1 });
  });

  it('asks nothing about a series cut in two, and all of it from the first occurrence on', async () => {
    const tail = { ...into, scope: 'this_and_future' as const };
    const cut = await prepareSavedMove(OCCURRENCE, tail, reads);
    expect(cut).toMatchObject({ loss: NOTHING_LOST, whole: null });
    const first = await prepareSavedMove(
      OCCURRENCE,
      { ...tail, occurrenceIso: '2026-06-01T09:00:00.000Z' },
      reads,
    );
    expect(first.loss.changed).toBe(1);
    expect(first.whole).not.toBeNull();
  });

  it('counts by the rule the save writes', async () => {
    // Ended on 8 June: the changed one of the 15 June has no place any more.
    const later = { ...CHANGED, id: 'e1::rid::2026-06-15T09:00:00Z' } as AnewEvent;
    reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows: [CHANGED, later] });
    const shorter = await prepareSavedMove(
      SERIES,
      { ...into, scope: null, rrule: 'FREQ=WEEKLY;COUNT=2' },
      reads,
    );
    expect(shorter.loss).toEqual({ ...NOTHING_LOST, series: true, changed: 1, outside: 1 });
    // Switched off: a single appointment, and no series that misses one.
    const single = await prepareSavedMove(SERIES, { ...into, scope: null, rrule: null }, reads);
    expect(single.loss).toEqual(NOTHING_LOST);
    // Its deletions are still judged against the series read.
    expect(single.whole?.rows).toHaveLength(2);
  });

  it('counts by the rule the series stands on where the form holds one for another start', async () => {
    // Moved to Tuesday, and the rule touched there: the save moves the changed
    // occurrence's own with it.
    const tuesdays = { ...into, scope: null, rrule: 'FREQ=WEEKLY;BYDAY=TU;COUNT=12' };
    const lossOf = async (form: Partial<SavedMoveForm>) =>
      (await prepareSavedMove(SERIES, { ...tuesdays, ...form }, reads)).loss;
    const back = { ...NOTHING_LOST, series: true, changed: 1 };
    expect(await lossOf({ ruleSetAt: '2026-06-02T09:00:00.000Z' })).toEqual(back);
    expect(await lossOf({ zoneAnswered: true })).toEqual(back);
    // Set where the series starts, in another spelling: the rule it gets.
    expect(await lossOf({ ruleSetAt: '2026-06-01T09:00:00Z' })).toEqual({
      ...NOTHING_LOST,
      series: true,
      outside: 1,
    });
    // Switched off, wherever it was set.
    expect(await lossOf({ rrule: null, zoneAnswered: true })).toEqual(NOTHING_LOST);
  });

  it('names no guests where the save invites them anew', async () => {
    const guests = async (event: AnewEvent, form: Partial<SavedMoveForm>) =>
      (await prepareSavedMove(event, { ...into, ...form }, reads)).loss.guests;
    expect(await guests(MEETING, { scope: 'occurrence' })).toBe(true);
    // Only an occurrence taken out is created with the invitations chosen.
    expect(await guests(MEETING, { scope: 'occurrence', sendInvitations: true })).toBe(false);
    expect(await guests(MEETING, { scope: null, sendInvitations: true })).toBe(true);
    // They go as a file.
    expect(await guests(MEETING, { scope: null, byFile: true })).toBe(false);
  });

  it('answers the form it was asked about, and no other', async () => {
    const moved = await prepareSavedMove(SERIES, into, reads);
    expect(moved.key).toBe(savedMoveKey({ ...into, source: null }));
    const others: Partial<SavedMoveForm>[] = [
      { scope: 'this_and_future' },
      { occurrenceIso: null },
      { rrule: null },
      { ruleSetAt: '2026-06-02T09:00:00.000Z' },
      { zoneAnswered: true },
      { byFile: true },
      { sendInvitations: true },
      { target: { id: 'c3', account_id: 'acc-2' } },
    ];
    for (const other of others) expect(savedMoveKey({ ...into, ...other })).not.toBe(moved.key);
  });

  it('loses nothing where the account moves it', async () => {
    const same = { ...into, target: { id: 'c2', account_id: 'acc-1' }, byFile: true };
    expect(await prepareSavedMove(SERIES, same, reads)).toEqual({
      key: savedMoveKey(same),
      loss: NOTHING_LOST,
      whole: null,
    });
  });

  it('gives the opened row the deletions just read, and nothing else', async () => {
    const elsewhere = {
      ...SERIES,
      title: 'Anders',
      recurrence: { rrule: 'FREQ=DAILY', exceptions: ['2026-06-29T09:00:00Z'] },
    } as unknown as AnewEvent;
    const row = withReadExceptions(SERIES, {
      key,
      loss: NOTHING_LOST,
      whole: { series: elsewhere, rows: [] },
    });
    expect(row).toEqual({
      ...SERIES,
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: ['2026-06-29T09:00:00Z'] },
    });
    expect(withReadExceptions(SERIES, null)).toBe(SERIES);
  });
});

describe('waitingWhenSlow', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  const waiting = (opens = true) => {
    const log: string[] = [];
    const show = () => {
      log.push('show');
      return opens;
    };
    // Gone a moment after it is told to go, as a dialog is.
    const hide = async () => {
      await new Promise((resolve) => setTimeout(resolve, 10));
      log.push('gone');
    };
    return { log, wait: { show, hide } };
  };

  it('shows the wait for a slow read only, and is rid of it before it answers', async () => {
    const { log, wait } = waiting();
    expect(await waitingWhenSlow(() => Promise.resolve(1), wait)).toBe(1);
    await vi.advanceTimersByTimeAsync(5000);
    expect(log).toEqual([]);
    let done: (value: number) => void = () => {};
    const read = () => new Promise<number>((resolve) => (done = resolve));
    const slow = waitingWhenSlow(read, wait).then((value) => log.push(`answer ${value}`));
    await vi.advanceTimersByTimeAsync(299);
    expect(log).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(log).toEqual(['show']);
    done(2);
    await vi.advanceTimersByTimeAsync(10);
    await slow;
    expect(log).toEqual(['show', 'gone', 'answer 2']);
  });

  it('takes the wait away after a read that failed too, and only its own', async () => {
    const failing = () =>
      new Promise((_resolve, reject) => setTimeout(() => reject(new Error('x')), 1000));
    for (const [opens, expected] of [
      [true, ['show', 'gone']],
      // It opened none: another dialog is up.
      [false, ['show']],
    ] as const) {
      const { log, wait } = waiting(opens);
      const failed = expect(waitingWhenSlow(failing, wait)).rejects.toThrow('x');
      await vi.advanceTimersByTimeAsync(1010);
      await failed;
      expect(log).toEqual(expected);
    }
  });

  it('leaves the wait to say why, where the surface says it there', async () => {
    const fail = (after: number) => () =>
      new Promise((_resolve, reject) => setTimeout(() => reject(new Error('x')), after));
    for (const [after, opens, expected, thrown] of [
      [1000, true, ['show', 'said x'], 'said'],
      [1000, false, ['show'], 'x'],
      // Over before anything was shown.
      [100, true, [], 'x'],
    ] as const) {
      const { log, wait } = waiting(opens);
      const saying = {
        ...wait,
        failed: (err: unknown) => {
          log.push(`said ${(err as Error).message}`);
          return new Error('said');
        },
      };
      const failed = expect(waitingWhenSlow(fail(after), saying)).rejects.toThrow(thrown);
      await vi.advanceTimersByTimeAsync(1010);
      await failed;
      expect(log).toEqual(expected);
    }
  });
});
