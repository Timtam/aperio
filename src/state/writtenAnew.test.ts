import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  type AnewEvent,
  anewLoss,
  type AnewReads,
  movesWithProvider,
  NOTHING_LOST,
  prepareAnew,
  prepareSavedMove,
  sayingWhenSlow,
  SeriesNotLoadedError,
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
  const into = {
    scope: 'series' as const,
    byFile: false,
    invitesAnew: false,
    source: ICLOUD,
    target: { account_id: 'acc-2' },
  };

  it('reads the whole series from its provider, for the save to write from', async () => {
    const moved = await prepareSavedMove(OCCURRENCE, into, reads);
    expect(reads.getWholeSeries.mock.calls).toEqual([[SERIES, true]]);
    expect(moved.whole?.rows).toEqual([CHANGED]);
    expect(moved.loss).toEqual({ ...NOTHING_LOST, series: true, changed: 1 });
  });

  it('asks nothing about a series cut in two, and all of it from the first occurrence on', async () => {
    const cut = await prepareSavedMove(
      OCCURRENCE,
      { ...into, cutIso: '2026-06-22T09:00:00.000Z' },
      reads,
    );
    expect(cut).toEqual({ loss: NOTHING_LOST, whole: null });
    const first = await prepareSavedMove(
      OCCURRENCE,
      { ...into, cutIso: '2026-06-01T09:00:00.000Z' },
      reads,
    );
    expect(first.loss.changed).toBe(1);
    expect(first.whole).not.toBeNull();
  });

  it('names no guests where the save invites them anew', async () => {
    const told = await prepareSavedMove(MEETING, { ...into, scope: 'occurrence' }, reads);
    expect(told.loss.guests).toBe(true);
    const invited = await prepareSavedMove(
      MEETING,
      { ...into, scope: 'occurrence', invitesAnew: true },
      reads,
    );
    expect(invited.loss.guests).toBe(false);
  });

  it('loses nothing where the account moves it', async () => {
    const same = { ...into, target: { account_id: 'acc-1' }, byFile: true };
    expect(await prepareSavedMove(SERIES, same, reads)).toEqual({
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

describe('sayingWhenSlow', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('says that it is still reading after a second, and nothing of a quick read', async () => {
    const say = vi.fn();
    expect(await sayingWhenSlow(() => Promise.resolve(1), say)).toBe(1);
    await vi.advanceTimersByTimeAsync(5000);
    expect(say).not.toHaveBeenCalled();
    let done: (value: number) => void = () => {};
    const slow = sayingWhenSlow(() => new Promise<number>((resolve) => (done = resolve)), say);
    await vi.advanceTimersByTimeAsync(1000);
    expect(say).toHaveBeenCalledTimes(1);
    done(2);
    expect(await slow).toBe(2);
    // A read that fails says no more either.
    await expect(sayingWhenSlow(() => Promise.reject(new Error('x')), say)).rejects.toThrow('x');
    await vi.advanceTimersByTimeAsync(5000);
    expect(say).toHaveBeenCalledTimes(1);
  });
});
