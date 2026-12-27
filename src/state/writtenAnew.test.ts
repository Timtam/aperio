import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  type AnewEvent,
  anewLoss,
  type AnewReads,
  movesInSteps,
  movesWithProvider,
  NOTHING_LOST,
  prepareAnew,
  prepareSavedMove,
  savedMoveKey,
  type SavedMoveForm,
  timesStand,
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

  it('creates nothing in steps, whatever the series brings', () => {
    const steps = { recurrence_capabilities: { deletions_in_steps: true } };
    const byFile = { ...SERIES, invites_by_file: true };
    expect(movesInSteps(byFile, from, { ...steps, account_id: 'acc-1' })).toBe(false);
    expect(movesInSteps(byFile, from, { ...steps, account_id: 'acc-2' })).toBe(true);
    expect(movesInSteps(SERIES, from, { ...steps, account_id: 'acc-1' })).toBe(true);
    const bare = { ...SERIES, recurrence: { rrule: 'FREQ=WEEKLY' } };
    expect(movesInSteps(bare, from, steps)).toBe(false);
    expect(movesInSteps(bare, from, steps, [CHANGED])).toBe(true);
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
    const target = { id: 'c2', account_id: 'acc-2' };
    for (const [mode, live, movesTo] of [
      ['move', true, 'c2'],
      ['copy', false, undefined],
      ['duplicate', false, undefined],
    ] as const) {
      reads.getWholeSeries.mockClear();
      const ready = await prepareAnew(OCCURRENCE, { mode, target }, reads);
      expect(reads.getWholeSeries.mock.calls).toEqual([[SERIES, live, movesTo]]);
      expect(ready).not.toHaveProperty('kept');
      expect(ready.loss).toEqual({ ...NOTHING_LOST, series: true, changed: 1 });
      // The changed occurrence is no deletion of the new series.
      expect(ready.row.recurrence?.exceptions).toEqual(['2026-06-15T09:00:00Z']);
    }
  });

  it('says that a series moves as Aperio last read it', async () => {
    const target = { id: 'c2', account_id: 'acc-2' };
    const kept = { series: SERIES, rows: [] };
    reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows: [CHANGED], kept });
    const ready = await prepareAnew(SERIES, { mode: 'move', target }, reads);
    expect(ready.kept).toBe(kept);
    // What the move loses is asked by what was read then.
    expect(ready.loss).toEqual({ ...NOTHING_LOST, series: true, changed: 1 });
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
    expect(single).toEqual({
      row: MEETING,
      changed: [],
      loss: { ...NOTHING_LOST, guests: true },
    });
    // Moved by its account: everything stays with it.
    const byFile = { ...SERIES, invites_by_file: true, cancelled: true } as AnewEvent;
    const as = { mode: 'move', source: ICLOUD, target: { account_id: 'acc-1' } } as const;
    expect(await prepareAnew(byFile, as, reads)).toEqual({
      row: byFile,
      changed: [],
      loss: NOTHING_LOST,
    });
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

/** A calendar that takes the changed occurrences with a new series. */
const TAKES = {
  account_id: 'acc-2',
  recurrence_capabilities: { deletions_in_steps: false, takes_changed_occurrences: true },
};
/** Changed on their own, behind the end of the series, and deleted. */
const BEHIND = { ...CHANGED, id: 'e1::rid::2026-08-31T09:00:00Z' } as AnewEvent;
const DELETED = { ...CHANGED, id: 'e1::rid::2026-06-29T09:00:00Z', cancelled: true } as AnewEvent;

describe('the changed occurrences a calendar takes with a new series', () => {
  it('go along with a move, a copy and a duplicate, and nothing is lost', async () => {
    reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows: [CHANGED, BEHIND, DELETED] });
    for (const mode of ['move', 'copy', 'duplicate'] as const) {
      const ready = await prepareAnew(SERIES, { mode, target: TAKES }, reads);
      expect(ready.loss).toEqual({ ...NOTHING_LOST, series: true });
      expect(ready.changed).toEqual([
        { ...CHANGED, recurrence: null },
        { ...BEHIND, recurrence: null },
      ]);
      // The deleted one is a deletion of the new series.
      expect(ready.row.recurrence?.exceptions).toEqual([
        '2026-06-15T09:00:00Z',
        '2026-06-29T09:00:00.000Z',
      ]);
    }
  });

  describe('one by one, as Exchange and Google do', () => {
    const STEPS = {
      account_id: 'acc-2',
      recurrence_capabilities: { deletions_in_steps: true, takes_changed_occurrences: true },
    };
    const on = (day: string, over: Partial<AnewEvent> = {}) =>
      ({ ...CHANGED, id: `e1::rid::${day}T09:00:00Z`, ...over }) as AnewEvent;
    afterEach(() => {
      vi.useRealTimers();
    });

    it('go along where they are not over before today', async () => {
      vi.useFakeTimers({ now: new Date(2026, 5, 22, 15, 0) });
      const from = (day: string) => ({ start: `${day}T10:00:00.000Z`, end: `${day}T11:00:00.000Z` });
      const rows = [
        // Over.
        on('2026-06-08', from('2026-06-08')),
        // Moved from the past to a day to come, and the other way round.
        on('2026-06-15', from('2026-07-01')),
        on('2026-07-06', from('2026-06-17')),
        // Today, though its hour has passed.
        on('2026-06-22', from('2026-06-22')),
      ];
      reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows });
      const ready = await prepareAnew(SERIES, { mode: 'copy', target: STEPS }, reads);
      expect(ready.changed.map((row) => row.id)).toEqual(
        ['2026-06-15', '2026-07-06', '2026-06-22'].map((day) => `e1::rid::${day}T09:00:00Z`),
      );
      expect(ready.loss).toEqual({ ...NOTHING_LOST, series: true, changed: 1 });
    });

    it('stay behind where the new series has no occurrence for them', async () => {
      vi.useFakeTimers({ now: new Date(2026, 4, 1) });
      reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows: [CHANGED, BEHIND] });
      const ready = await prepareAnew(SERIES, { mode: 'copy', target: STEPS }, reads);
      expect(ready.changed.map((row) => row.id)).toEqual([CHANGED.id]);
      expect(ready.loss).toEqual({ ...NOTHING_LOST, series: true, outside: 1 });
    });
  });

  it('are counted where the calendar takes none, or cannot store the one', async () => {
    const lost = { ...NOTHING_LOST, series: true, changed: 1 };
    const other = { account_id: 'acc-2', recurrence_capabilities: { deletions_in_steps: false } };
    const none = await prepareAnew(SERIES, { mode: 'copy', target: other }, reads);
    expect(none).toMatchObject({ changed: [], loss: lost });
    // It names no occurrence that can be read.
    const nameless = { ...CHANGED, id: 'e1::rid::neulich' } as AnewEvent;
    reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows: [CHANGED, nameless] });
    const some = await prepareAnew(SERIES, { mode: 'copy', target: TAKES }, reads);
    expect(some.changed.map((row) => row.id)).toEqual([CHANGED.id]);
    expect(some.loss).toEqual(lost);
    // It stands on a zone the calendar does not store; the series does not.
    const abroad = { ...CHANGED, tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' } as AnewEvent;
    reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows: [abroad] });
    const berlin = { ...TAKES, time_zones: ['Europe/Berlin'], occurrence_zone: true };
    const foreign = await prepareAnew(SERIES, { mode: 'copy', target: berlin }, reads);
    expect(foreign).toMatchObject({ changed: [], loss: lost, refusal: undefined });
    // One that keeps no zone of an occurrence's own has it in the series'.
    const exchange = { ...berlin, occurrence_zone: false };
    const held = await prepareAnew(SERIES, { mode: 'copy', target: exchange }, reads);
    expect(held.changed).toMatchObject([
      { start: CHANGED.start, tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' },
    ]);
    expect(held.loss).toEqual({ ...NOTHING_LOST, series: true });
  });

  it('keep their own zones, each edge its own, as the calendar stores them', async () => {
    const abroad = { ...CHANGED, tzid: 'Asia/Tokyo', end_tzid: 'Asia/Seoul' } as AnewEvent;
    reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows: [abroad] });
    const target = { ...TAKES, time_zones: 'all' as const, end_zone: true };
    const ready = await prepareAnew(SERIES, { mode: 'move', target }, reads);
    expect(ready.changed).toMatchObject([{ tzid: 'Asia/Tokyo', end_tzid: 'Asia/Seoul' }]);
  });

  it('stand in for the day of a series of days, whatever instant its row names', async () => {
    const midnight = (day: number) => new Date(2026, 5, day).toISOString();
    const days = {
      ...SERIES,
      all_day: true,
      start: midnight(1),
      end: midnight(2),
      tzid: null,
      end_tzid: null,
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] },
    } as unknown as AnewEvent;
    // As Exchange may keep it: half a day off this device's midnight.
    const at = new Date(new Date(2026, 5, 8).getTime() + 11 * 3_600_000).toISOString();
    const before = new Date(new Date(2026, 5, 15).getTime() - 11 * 3_600_000).toISOString();
    const row = (slot: string) =>
      ({ ...days, id: `e1::rid::${slot}`, recurrence: null }) as unknown as AnewEvent;
    reads.getEventById.mockResolvedValue(days);
    reads.getWholeSeries.mockResolvedValue({ series: days, rows: [row(at), row(before)] });
    const ready = await prepareAnew(days, { mode: 'move', target: TAKES }, reads);
    expect(ready.changed.map((changed) => Date.parse(changed.id.split('::rid::')[1]))).toEqual([
      Date.parse(midnight(8)),
      Date.parse(midnight(15)),
    ]);
  });
});

describe("prepareSavedMove (an editor's save into another calendar)", () => {
  const into: SavedMoveForm = {
    scope: 'series',
    occurrenceIso: '2026-06-22T09:00:00.000Z',
    rrule: 'FREQ=WEEKLY;COUNT=10',
    ruleSetAt: null,
    zoneAnswered: false,
    timesStand: true,
    elsewhere: true,
    byFile: false,
    sendInvitations: false,
    source: ICLOUD,
    target: { id: 'c2', account_id: 'acc-2' },
  };
  const key = savedMoveKey(into);

  it('reads the whole series from its provider, for the save to write from', async () => {
    const moved = await prepareSavedMove(OCCURRENCE, into, reads);
    expect(reads.getWholeSeries.mock.calls).toEqual([[SERIES, true, 'c2']]);
    expect(moved.whole?.rows).toEqual([CHANGED]);
    expect(moved.loss).toEqual({ ...NOTHING_LOST, series: true, changed: 1 });
  });

  it('asks nothing about what stays behind a cut, and all of it from the first occurrence on', async () => {
    const tail = { ...into, scope: 'this_and_future' as const };
    const cut = await prepareSavedMove(OCCURRENCE, tail, reads);
    expect(cut).toMatchObject({ split: true, loss: { changed: 0, outside: 0 }, changed: [] });
    const first = await prepareSavedMove(
      OCCURRENCE,
      { ...tail, occurrenceIso: '2026-06-01T09:00:00.000Z' },
      reads,
    );
    expect(first.loss.changed).toBe(1);
    expect(first.whole).not.toBeNull();
    for (const call of reads.getWholeSeries.mock.calls) {
      expect(call).toEqual([SERIES, true, 'c2']);
    }
  });

  it('asks the provider again from the first occurrence on, for that does not wait', async () => {
    const kept = { series: SERIES, rows: [], kept: { series: SERIES, rows: [] } };
    reads.getWholeSeries.mockResolvedValueOnce(kept);
    const occurrenceIso = '2026-06-01T09:00:00.000Z';
    const form = { ...into, scope: 'this_and_future' as const, occurrenceIso };
    const moved = await prepareSavedMove(OCCURRENCE, form, reads);
    expect(moved.whole?.rows).toEqual([CHANGED]);
    expect(reads.getWholeSeries.mock.calls[1]).toEqual([SERIES, true, undefined]);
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

  it('brings the changed occurrences where the calendar takes them and they stay put', async () => {
    reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows: [CHANGED, BEHIND] });
    const takes = { ...into, scope: null, target: { id: 'c2', ...TAKES } };
    const saved = async (form: Partial<SavedMoveForm>) => {
      const { changed, loss } = await prepareSavedMove(SERIES, { ...takes, ...form }, reads);
      return { changed: changed.map((row) => row.id), lost: [loss.changed, loss.outside] };
    };
    const both = [CHANGED.id, BEHIND.id];
    expect(await saved({})).toEqual({ changed: both, lost: [0, 0] });
    // Another rule on the same start: what lies behind its end is cut off.
    expect(await saved({ rrule: 'FREQ=WEEKLY;COUNT=9' })).toEqual({
      changed: [CHANGED.id],
      lost: [0, 1],
    });
    // The series moves: its occurrences leave the places the rows name.
    for (const form of [
      { timesStand: false },
      { zoneAnswered: true },
      { ruleSetAt: '2026-06-02T09:00:00.000Z' },
    ]) {
      expect(await saved(form)).toEqual({ changed: [], lost: [1, 1] });
    }
    // Changed elsewhere since it was opened: the save writes other times than
    // the ones the rows belong to.
    const end = new Date(Date.parse(SERIES.end) + 3_600_000).toISOString();
    const longer = { ...SERIES, end };
    reads.getWholeSeries.mockResolvedValueOnce({ series: longer, rows: [CHANGED, BEHIND] });
    expect(await saved({})).toEqual({ changed: [], lost: [1, 1] });
    // No series, no changed occurrence of it.
    expect(await saved({ rrule: null })).toEqual({ changed: [], lost: [0, 0] });
    expect(await saved({ target: into.target })).toEqual({ changed: [], lost: [1, 1] });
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
      { timesStand: false },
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
      changed: [],
      split: false,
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
      split: false,
      loss: NOTHING_LOST,
      changed: [],
      whole: { series: elsewhere, rows: [] },
    });
    expect(row).toEqual({
      ...SERIES,
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: ['2026-06-29T09:00:00Z'] },
    });
    expect(withReadExceptions(SERIES, null)).toBe(SERIES);
  });
});

describe('timesStand', () => {
  it('compares instants, the kind and both zones', () => {
    const opened = {
      start: '2026-06-01T09:00:00Z',
      end: '2026-06-01T10:00:00Z',
      all_day: false,
      tzid: 'Europe/Berlin',
    };
    const saved = { ...opened, start: '2026-06-01T09:00:00.000Z', end_tzid: null };
    expect(timesStand(opened, saved)).toBe(true);
    for (const other of [
      { start: '2026-06-01T08:00:00Z' },
      { end: '2026-06-01T11:00:00Z' },
      { all_day: true },
      { tzid: null },
      { end_tzid: 'Asia/Tokyo' },
    ]) {
      expect(timesStand(opened, { ...saved, ...other })).toBe(false);
    }
  });

  it('compares the days of an all-day appointment, however they are spelled', () => {
    const midnight = (day: number, hours = 0) =>
      new Date(new Date(2026, 9, day).getTime() + hours * 3_600_000).toISOString();
    const opened = { start: midnight(25), end: midnight(26), all_day: true };
    // An hour short: a day read as 24 hours where the clock goes back in it.
    expect(timesStand(opened, { ...opened, end: midnight(26, -1) })).toBe(true);
    expect(timesStand(opened, { ...opened, end: midnight(27) })).toBe(false);
    expect(timesStand(opened, { ...opened, start: midnight(24) })).toBe(false);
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

describe('prepareSavedMove, where the save cuts the series (S9)', () => {
  /** An occurrence of the series at `slot`, changed on its own. */
  const own = (slot: string, over: Partial<AnewEvent> = {}) =>
    ({
      ...SERIES,
      id: `e1::rid::${slot}`,
      start: slot,
      end: new Date(Date.parse(slot) + 3_600_000).toISOString(),
      title: 'Rückblick',
      recurrence: null,
      ...over,
    }) as unknown as AnewEvent;
  const NEXT = own('2026-06-29T09:00:00.000Z');
  const HERE = own('2026-06-22T09:00:00.000Z');
  const CANCELLED = own('2026-07-06T09:00:00.000Z', { cancelled: true });
  const LAST = own('2026-08-03T09:00:00.000Z');
  const cuts: SavedMoveForm = {
    scope: 'this_and_future',
    occurrenceIso: '2026-06-22T09:00:00.000Z',
    rrule: 'FREQ=WEEKLY;COUNT=10',
    ruleSetAt: null,
    zoneAnswered: false,
    timesStand: true,
    elsewhere: false,
    byFile: false,
    sendInvitations: false,
    source: ICLOUD,
    target: { id: 'c1', ...TAKES },
  };
  const cut = async (form: Partial<SavedMoveForm> = {}, event = OCCURRENCE) => {
    const { changed, loss } = await prepareSavedMove(event, { ...cuts, ...form }, reads);
    const slots = changed.map((row) => new Date(row.id.split('::rid::')[1]).toISOString());
    return { changed: slots, lost: [loss.changed, loss.outside] };
  };
  const [next, last] = [NEXT.start, LAST.start];
  beforeEach(() => {
    const rows = [CHANGED, NEXT, CANCELLED, LAST];
    reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows });
  });

  it('takes the ones after the cut along, as the provider has them now', async () => {
    expect(await cut()).toEqual({ changed: [next, last], lost: [0, 0] });
    // What Aperio last read will do where the provider cannot be asked.
    expect(reads.getWholeSeries.mock.calls).toEqual([[SERIES, true, 'c1']]);
  });

  it('takes them along where the series itself is open, as on the phone', async () => {
    expect(await cut({}, SERIES)).toEqual({ changed: [next, last], lost: [0, 0] });
    expect(await cut({ timesStand: false }, SERIES)).toEqual({ changed: [], lost: [2, 0] });
  });

  it('counts them where the calendar cannot take them', async () => {
    const target = { id: 'c1', account_id: 'acc-1' };
    expect(await cut({ target })).toEqual({ changed: [], lost: [2, 0] });
  });

  it('counts them where every occurrence moves', async () => {
    const lost = { changed: [], lost: [2, 0] };
    expect(await cut({ timesStand: false })).toEqual(lost);
    expect(await cut({ zoneAnswered: true })).toEqual(lost);
    expect(await cut({ ruleSetAt: '2026-06-23T09:00:00.000Z' })).toEqual(lost);
    // The occurrence opened stands at another time than its series has: the
    // whole new part takes that.
    const later = { ...OCCURRENCE, start: '2026-06-22T12:00:00.000Z' } as AnewEvent;
    expect(await cut({}, later)).toEqual(lost);
  });

  it('counts the one it cuts at, for the new part begins with the series there', async () => {
    const rows = [HERE, NEXT];
    reads.getWholeSeries.mockResolvedValue({ series: SERIES, rows });
    expect(await cut()).toEqual({ changed: [next], lost: [1, 0] });
    expect(await cut({ timesStand: false })).toEqual({ changed: [], lost: [2, 0] });
    // A single appointment stands there with the series' details as well.
    expect(await cut({ rrule: null })).toEqual({ changed: [], lost: [1, 0] });
    reads.getWholeSeries.mockResolvedValue({
      series: SERIES,
      rows: [{ ...HERE, cancelled: true }, NEXT],
    });
    expect(await cut()).toEqual({ changed: [next], lost: [0, 0] });
  });

  it('reads the series by the id it was opened by', async () => {
    // Exchange gives a series another id with each change.
    reads.getEventById.mockResolvedValue({ ...SERIES, id: 'e1-changed' });
    await cut();
    expect(reads.getWholeSeries.mock.calls[0][0]).toMatchObject({ id: SERIES.id });
  });

  it('drops the ones a new rule makes no occurrence for', async () => {
    // Three from the series' first on are gone before the cut: two are left.
    expect(await cut({ rrule: 'FREQ=WEEKLY;COUNT=5' })).toEqual({
      changed: [next],
      lost: [0, 1],
    });
    expect(await cut({ rrule: 'FREQ=WEEKLY;INTERVAL=2' })).toEqual({
      changed: [last],
      lost: [0, 1],
    });
    // It repeats no more: no series misses one.
    expect(await cut({ rrule: null })).toEqual({ changed: [], lost: [0, 0] });
    expect(await cut({ rrule: null, timesStand: false })).toEqual({ changed: [], lost: [0, 0] });
  });

  it('leaves a whole series in its own calendar to its own save', async () => {
    const first = await prepareSavedMove(
      OCCURRENCE,
      { ...cuts, occurrenceIso: '2026-06-01T09:00:00.000Z' },
      reads,
    );
    expect(first).toMatchObject({ split: false, loss: NOTHING_LOST, whole: null });
  });

  it('takes a day by its name, however it is spelled', async () => {
    const midnight = (day: number) => new Date(2026, 5, day).toISOString();
    const days = {
      ...SERIES,
      all_day: true,
      tzid: null,
      end_tzid: null,
      start: midnight(1),
      end: midnight(2),
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
    } as unknown as AnewEvent;
    const off = (day: number, hours: number) =>
      new Date(new Date(2026, 5, day).getTime() + hours * 3_600_000).toISOString();
    const row = (slot: string) => ({ ...days, id: `e1::rid::${slot}`, recurrence: null }) as AnewEvent;
    reads.getEventById.mockResolvedValue(days);
    reads.getWholeSeries.mockResolvedValue({
      series: days,
      rows: [row(off(22, 11)), row(off(29, -11))],
    });
    const opened = { ...OCCURRENCE, ...days, id: OCCURRENCE.id, start: midnight(22), end: midnight(23) };
    const { changed } = await prepareSavedMove(
      opened as AnewEvent,
      { ...cuts, occurrenceIso: midnight(22), rrule: 'FREQ=WEEKLY' },
      reads,
    );
    expect(changed.map((one) => Date.parse(one.id.split('::rid::')[1]))).toEqual([
      Date.parse(midnight(29)),
    ]);
  });
});
