import { describe, expect, it, vi } from 'vitest';

import {
  canonicalZoneThroughCore,
  eventZoneFormJson,
  expansionClockThroughCore,
  movedSlotsJson,
  seriesClockChangeJson,
  seriesClockZoneThroughCore,
} from '../wasm/coreRules';

import {
  answeredTail,
  asNewSeries,
  firstOccurrenceFrom,
  newSeriesRecurrence,
  futureCarryRow,
  occurrenceOfSeries,
  pairedOccurrence,
  planSeriesSplit,
  readSeriesRows,
  rowsWithMovedSlots,
  seriesClockChange,
  zoneAppliedSeries,
  zoneSlotMoves,
  ruleFromCut,
  deviceDefaultZone,
  deviceZoneFacts,
  deviceZoneName,
  movedTailRule,
  nextZoneAnswer,
  tailSeriesFor,
  TailShiftRefusedError,
  seriesEndOf,
  seriesFromCut,
  seriesMaybeShownTwice,
  seriesTailMayStand,
  seriesTailRemoved,
  changedOccurrences,
  cutoffDay,
  deletedSlots,
  expandAll,
  installSeriesClockRules,
  thisAndFutureDeletedKey,
  truncateRRuleBefore,
  writeSeriesSplit,
  type SeriesCutPlan,
  type SeriesSplitPlan,
  type TailRecurrence,
  type TailRuleMove,
  type WholeSeriesPlan,
  installEventZoneFormRules,
} from '@aperio/shared';
import { Facts, coreError } from '../testing/coreErrors';

/** The tail's repeat with its zone in one object, as these cases read it.
 *  A case that names only the master's start zone stands for a stored row,
 *  whose end runs on it; the tail writes the zone on the event, of its start
 *  and of its end alike. */
function tailRecurrenceFor(input: Parameters<typeof tailSeriesFor>[0]): TailRecurrence | null {
  const { master } = input;
  const series = tailSeriesFor({
    ...input,
    master: { ...master, end_tzid: master.end_tzid === undefined ? (master.tzid ?? null) : master.end_tzid },
  });
  expect(series.end_tzid).toBe(series.tzid);
  if (series.recurrence === null) {
    // No rule, no series: a single event, which keeps the master's zone
    // while it keeps its kind (F2) and takes none where it changes it.
    expect(series.tzid).toBe(
      input.tail.all_day === master.all_day ? (input.plan.tail.tzid ?? null) : null,
    );
    return null;
  }
  return { ...series.recurrence, tzid: series.tzid };
}

/** A weekly Monday series, ten times, starting 2026-08-03. */
const weekly = {
  id: 'ev-1',
  start: '2026-08-03T08:00:00.000Z',
  end: '2026-08-03T09:00:00.000Z',
  all_day: false,
  recurrence: {
    rrule: 'FREQ=WEEKLY;COUNT=10',
    exceptions: [] as string[],
  },
  tzid: null as string | null,
};

/** The plan, which must keep a head. */
function cutOf(plan: SeriesSplitPlan | null): SeriesCutPlan {
  expect(plan?.kind).toBe('cut');
  return plan as SeriesCutPlan;
}

/** The plan, which must have no head. */
function wholeOf(plan: SeriesSplitPlan | null): WholeSeriesPlan {
  expect(plan?.kind).toBe('whole');
  return plan as WholeSeriesPlan;
}

describe('planSeriesSplit', () => {
  it('ends the head before the cutoff and gives the tail what is left', () => {
    // Split at the fourth occurrence: three stay, seven move.
    const plan = planSeriesSplit(weekly, '2026-08-24T08:00:00.000Z', []);
    expect(plan).not.toBeNull();
    expect(plan?.occurrencesBefore).toBe(3);
    expect(cutOf(plan).headRule).toContain('UNTIL=20260824T075959Z');
    expect(cutOf(plan).headRule).not.toContain('COUNT');
    expect(plan?.tail.rrule).toBe('FREQ=WEEKLY;COUNT=7');
  });

  it('counts the slots an EXDATE suppressed, not the visible occurrences', () => {
    // The second Monday was deleted. RFC-5545 COUNT counts it anyway, so the
    // tail must still be seven — counting what is VISIBLE would make it eight
    // and append an appointment past the end of the series.
    const withHole = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: ['2026-08-10T08:00:00.000Z'] },
    };
    const plan = planSeriesSplit(withHole, '2026-08-24T08:00:00.000Z', []);
    expect(plan?.occurrencesBefore).toBe(3);
    expect(plan?.tail.rrule).toBe('FREQ=WEEKLY;COUNT=7');
  });

  it('hands the tail the exceptions that belong to it, and keeps the rest out', () => {
    // One deleted occurrence on each side of the cutoff. The later one has to
    // travel: left behind, the tail would resurrect an appointment the user
    // explicitly deleted.
    const withHoles = {
      ...weekly,
      recurrence: {
        ...weekly.recurrence,
        exceptions: ['2026-08-10T08:00:00.000Z', '2026-09-07T08:00:00.000Z'],
      },
    };
    const plan = planSeriesSplit(withHoles, '2026-08-24T08:00:00.000Z', []);
    expect(plan?.tail.exceptions).toEqual(['2026-09-07T08:00:00.000Z']);
  });

  it('carries the zone verbatim, floating included', () => {
    const zoned = {
      ...weekly,
      recurrence: { ...weekly.recurrence },
      tzid: 'Europe/Berlin',
    };
    expect(planSeriesSplit(zoned, '2026-08-24T08:00:00.000Z', [])?.tail.tzid).toBe(
      'Europe/Berlin',
    );
    // A floating series stays floating: stamping only the tail would make the
    // two halves expand an hour apart across a DST boundary.
    expect(planSeriesSplit(weekly, '2026-08-24T08:00:00.000Z', [])?.tail.tzid).toBeNull();
  });

  it('leaves an open-ended series open', () => {
    const open = {
      ...weekly,
      recurrence: { ...weekly.recurrence, rrule: 'FREQ=WEEKLY' },
    };
    const plan = planSeriesSplit(open, '2026-08-24T08:00:00.000Z', []);
    expect(plan?.tail.rrule).toBe('FREQ=WEEKLY');
    expect(cutOf(plan).headRule).toContain('UNTIL=');
  });

  it('emits a date-only UNTIL for an all-day series, on the day BEFORE the cut', () => {
    // A DATE-valued series needs a DATE-valued UNTIL, or strict providers drop
    // the rule outright — and UNTIL is INCLUSIVE in date space, so it must name
    // the day before the split or the occurrence the user split away stays in
    // the truncated half as well, existing twice.
    //
    // The instants are built as LOCAL midnight, which is what an all-day event
    // actually holds (adapter-caldav's `naive_date_to_utc`). Read as UTC days
    // the bound lands on the cutoff day itself west of Greenwich, which is the
    // whole point of the local reading in `formatRRuleUntilDate`.
    const localMidnight = (y: number, m: number, d: number) =>
      new Date(y, m - 1, d).toISOString();
    const allDay = {
      ...weekly,
      all_day: true,
      start: localMidnight(2026, 8, 3),
      end: localMidnight(2026, 8, 4),
    };
    const plan = planSeriesSplit(allDay, localMidnight(2026, 8, 24), []);
    expect(cutOf(plan).headRule).toContain('UNTIL=20260823');
    expect(cutOf(plan).headRule).not.toContain('UNTIL=20260823T');
  });

  it('keeps a timed series UNTIL to the second', () => {
    // The counterpart: a timed series' UNTIL is a UTC datetime, one second
    // before the cutoff, and must NOT be read in local terms.
    const plan = planSeriesSplit(weekly, '2026-08-24T08:00:00.000Z', []);
    expect(cutOf(plan).headRule).toContain('UNTIL=20260824T075959Z');
  });

  it('truncates an all-day series to the day before, in local terms', () => {
    // Straight at the rule helper, since this is where the day is decided.
    const cut = new Date(2026, 7, 24);
    const rule = truncateRRuleBefore('FREQ=WEEKLY;COUNT=10', cut, { allDay: true });
    const p = (n: number) => String(n).padStart(2, '0');
    const dayBefore = new Date(cut.getTime() - 86_400_000);
    expect(rule).toContain(
      `UNTIL=${dayBefore.getFullYear()}${p(dayBefore.getMonth() + 1)}${p(
        dayBefore.getDate(),
      )}`,
    );
  });

  // Decision 118: nothing the calendar shows before the cutoff means no head.
  // Cutting anyway wrote a rule that ends before it starts — hidden from the
  // views, and the reminders fell back to the series start and rang on.
  it('has no head at the first occurrence', () => {
    const plan = wholeOf(planSeriesSplit(weekly, weekly.start, []));
    expect(plan.occurrencesBefore).toBe(0);
    expect(plan.tail.rrule).toBe('FREQ=WEEKLY;COUNT=10');
    expect('headRule' in plan).toBe(false);
  });

  it('has no head when the series starts off its own pattern', () => {
    // Monday start, Wednesdays only: the rule's first occurrence is the
    // Wednesday, and nothing comes before it.
    const offPattern = {
      ...weekly,
      recurrence: { ...weekly.recurrence, rrule: 'FREQ=WEEKLY;BYDAY=WE;COUNT=10' },
    };
    const plan = wholeOf(planSeriesSplit(offPattern, '2026-08-05T08:00:00.000Z', []));
    expect(plan.occurrencesBefore).toBe(0);
  });

  it('has no head when every earlier occurrence was deleted', () => {
    // The first two Mondays are gone; cutting at the third leaves nothing
    // shown before it — though COUNT still counts them, so the series keeps
    // eight from here.
    const bothGone = {
      ...weekly,
      recurrence: {
        ...weekly.recurrence,
        exceptions: ['2026-08-03T08:00:00.000Z', '2026-08-10T08:00:00.000Z'],
      },
    };
    const plan = wholeOf(planSeriesSplit(bothGone, '2026-08-17T08:00:00.000Z', []));
    expect(plan.occurrencesBefore).toBe(2);
    expect(plan.tail.rrule).toBe('FREQ=WEEKLY;COUNT=8');
    expect(plan.tail.exceptions).toEqual([]);
  });

  it('keeps a head when one earlier occurrence is still shown', () => {
    const oneGone = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: ['2026-08-03T08:00:00.000Z'] },
    };
    cutOf(planSeriesSplit(oneGone, '2026-08-17T08:00:00.000Z', []));
  });

  it('has no head at the first day of an all-day series, or of a zoned one', () => {
    const localMidnight = (y: number, m: number, d: number) =>
      new Date(y, m - 1, d).toISOString();
    const allDay = {
      ...weekly,
      all_day: true,
      start: localMidnight(2026, 8, 3),
      end: localMidnight(2026, 8, 4),
    };
    wholeOf(planSeriesSplit(allDay, allDay.start, []));
    const zoned = {
      ...weekly,
      recurrence: { ...weekly.recurrence },
      tzid: 'Europe/Berlin',
    };
    wholeOf(planSeriesSplit(zoned, zoned.start, []));
  });

  // Decision 125: the master's exceptions alone cannot say what is shown.
  // Exchange lists the slot of an occurrence changed in Outlook among them,
  // and shows it as a row of its own.
  it('keeps a head when an earlier occurrence was changed, not deleted (Exchange)', () => {
    const changedFirst = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: ['2026-08-03T08:00:00.000Z'] },
    };
    const moved = {
      ...weekly,
      id: 'ev-1::rid::2026-08-03T08:00:00.000Z',
      start: '2026-08-04T12:00:00.000Z',
      end: '2026-08-04T13:00:00.000Z',
      recurrence: null,
    };
    cutOf(planSeriesSplit(changedFirst, '2026-08-10T08:00:00.000Z', [moved]));
    // Without its row, the same master reads as nothing before.
    wholeOf(planSeriesSplit(changedFirst, '2026-08-10T08:00:00.000Z', []));
  });

  it('has no head when the only earlier occurrence was cancelled (Google)', () => {
    // Google writes no exception: it keeps the deleted occurrence as a
    // cancelled row of its own.
    const cancelled = {
      ...weekly,
      id: 'ev-1::rid::2026-08-03T08:00:00.000Z',
      recurrence: null,
      cancelled: true,
    };
    wholeOf(planSeriesSplit(weekly, '2026-08-10T08:00:00.000Z', [cancelled]));
  });

  it("counts a row by its slot, and ignores another series' rows", () => {
    const firstGone = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: ['2026-08-03T08:00:00.000Z'] },
    };
    // Another series' row on the same day is not this series' head.
    const other = {
      ...weekly,
      id: 'ev-9::rid::2026-08-03T08:00:00.000Z',
      recurrence: null,
    };
    wholeOf(planSeriesSplit(firstGone, '2026-08-10T08:00:00.000Z', [other]));
    // This series' row for a LATER slot, moved before the cutoff, is not in
    // the head either: a cut drops it.
    const laterMovedEarly = {
      ...weekly,
      id: 'ev-1::rid::2026-08-17T08:00:00.000Z',
      start: '2026-08-05T08:00:00.000Z',
      end: '2026-08-05T09:00:00.000Z',
      recurrence: null,
    };
    wholeOf(planSeriesSplit(firstGone, '2026-08-10T08:00:00.000Z', [laterMovedEarly]));
  });

  it("does not hide a new series' first occurrence behind a changed slot's exception", () => {
    // Exchange: the occurrence cut at was changed in Outlook, so its slot is
    // an exception of the master. The new series starts on that slot.
    const changedAtCut = {
      ...weekly,
      recurrence: {
        ...weekly.recurrence,
        exceptions: ['2026-08-24T08:00:00.000Z', '2026-09-07T08:00:00.000Z'],
      },
    };
    const plan = cutOf(planSeriesSplit(changedAtCut, '2026-08-24T08:00:00.000Z', []));
    expect(plan.tail.exceptions).toEqual(['2026-09-07T08:00:00.000Z']);
  });

  it("keeps the exception on the slot when the series is written whole", () => {
    // In place, the provider's row for that slot goes on standing in for it.
    const changedFirst = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: ['2026-08-03T08:00:00.000Z'] },
    };
    const plan = wholeOf(planSeriesSplit(changedFirst, weekly.start, []));
    expect(plan.tail.exceptions).toEqual(['2026-08-03T08:00:00.000Z']);
  });

  it('refuses an event that carries no rule', () => {
    // The caller must not fall through to a whole-series edit on this: that
    // moves every occurrence, which is what the scope question prevents.
    const single = { ...weekly, recurrence: null };
    expect(planSeriesSplit(single, '2026-08-24T08:00:00.000Z', [])).toBeNull();
  });
});

/** A row the provider keeps for one occurrence of `weekly` (`ev-1`), shown
 *  where `start` says, standing in for `slot`. */
type RecurringRow = {
  id: string;
  start: string;
  end: string;
  all_day: boolean;
  cancelled?: boolean;
  recurrence: null;
};
const rowOf = (
  slot: string,
  shown: { start: string; end: string } = {
    start: slot,
    end: new Date(Date.parse(slot) + 3_600_000).toISOString(),
  },
  extra: Partial<RecurringRow> = {},
  series = 'ev-1',
): RecurringRow => ({
  id: `${series}::rid::${slot}`,
  start: shown.start,
  end: shown.end,
  all_day: false,
  recurrence: null,
  ...extra,
});
/** The weekly series, a Monday at 08:00 UTC, without an end. */
const endless = {
  ...weekly,
  recurrence: { ...weekly.recurrence, rrule: 'FREQ=WEEKLY' },
};
const CUT = '2026-08-24T08:00:00.000Z';

describe('changedOccurrences', () => {
  it('counts the changed rows of this series, and neither a deletion nor another series', () => {
    const changed = rowOf('2026-09-07T08:00:00Z');
    // As a provider may spell a slot: counted all the same.
    const compact = { ...changed, id: `${weekly.id}::rid::20260914T080000Z` };
    const cancelled = rowOf('2026-09-21T08:00:00Z', undefined, { cancelled: true });
    const foreign = { ...changed, id: 'other::rid::2026-09-07T08:00:00Z' };
    const rows = [changed, compact, cancelled, foreign, weekly];
    expect(changedOccurrences(weekly, rows)).toEqual({ within: [changed, compact], outside: [] });
    // Exchange lists the changed slot among the exceptions too.
    const listed = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: ['2026-09-07T08:00:00.000Z'] },
    };
    expect(changedOccurrences(listed, [changed])).toEqual({ within: [changed], outside: [] });
  });

  it('tells apart the ones the rule has no occurrence for, and misses none without a rule', () => {
    // The series ends on 5 October: iCloud and Google keep the row behind it.
    const last = rowOf('2026-10-05T08:00:00Z');
    const behind = rowOf('2026-10-12T08:00:00Z');
    expect(changedOccurrences(weekly, [last, behind])).toEqual({
      within: [last],
      outside: [behind],
    });
    // By its slot, not by where it was moved to.
    const moved = rowOf('2026-10-05T08:00:00Z', {
      start: '2026-10-14T08:00:00.000Z',
      end: '2026-10-14T09:00:00.000Z',
    });
    expect(changedOccurrences(weekly, [moved]).within).toEqual([moved]);
    const single = { ...weekly, recurrence: null };
    expect(changedOccurrences(single, [last, behind])).toEqual({ within: [], outside: [] });
  });

  it('counts the changed occurrences of a series that is cancelled as a whole', () => {
    // The host takes the head's mark off its rows (`series_read`): what is left
    // cancelled is a deletion of its own.
    const off = { ...weekly, cancelled: true };
    const rows = [
      rowOf('2026-09-07T08:00:00Z'),
      rowOf('2026-09-14T08:00:00Z', undefined, { cancelled: true }),
    ];
    expect(changedOccurrences(off, rows)).toEqual({ within: [rows[0]], outside: [] });
  });
});

describe('deletedSlots (decision 134)', () => {
  it('reads a cancelled row as a deleted occurrence, with no exception for it', () => {
    // Google keeps a deleted occurrence that way.
    const cancelled = rowOf('2026-09-07T08:00:00Z', undefined, { cancelled: true, start: '2026-09-07T08:00:00Z', end: '2026-09-07T08:00:00Z' });
    expect(deletedSlots(weekly, [cancelled])).toEqual(['2026-09-07T08:00:00.000Z']);
  });

  it('reads an exception with a live row as a changed occurrence, not a deleted one', () => {
    // Exchange lists the slot of an occurrence changed in Outlook among the
    // exceptions, and keeps the occurrence as a row of its own.
    const master = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: ['2026-09-07T08:00:00.000Z'] },
    };
    const moved = rowOf('2026-09-07T08:00:00Z', {
      start: '2026-09-08T10:00:00.000Z',
      end: '2026-09-08T11:00:00.000Z',
    });
    expect(deletedSlots(master, [moved])).toEqual([]);
    // Without the row, the exception is a deletion, in its own spelling.
    expect(deletedSlots(master, [])).toEqual(['2026-09-07T08:00:00.000Z']);
  });

  it('names each slot once, in order, however it is spelled', () => {
    const master = {
      ...weekly,
      recurrence: {
        ...weekly.recurrence,
        exceptions: ['2026-09-14T08:00:00Z', '2026-09-07T08:00:00.000Z'],
      },
    };
    const cancelled = rowOf('2026-09-07T08:00:00Z', undefined, { cancelled: true });
    expect(deletedSlots(master, [cancelled])).toEqual([
      '2026-09-07T08:00:00.000Z',
      '2026-09-14T08:00:00Z',
    ]);
  });

  it('leaves the rows of other series alone', () => {
    const other = rowOf('2026-09-07T08:00:00Z', undefined, { cancelled: true }, 'ev-10');
    expect(deletedSlots(weekly, [other])).toEqual([]);
  });

  it('matches a day of a series of days however the day was spelled', () => {
    // A series of days names a day; another writer may have stored it hours
    // off the local midnight the occurrence has (decision 95).
    const monday = new Date(2026, 7, 31).toISOString();
    const days = {
      ...weekly,
      all_day: true,
      start: new Date(2026, 7, 3).toISOString(),
      end: new Date(2026, 7, 4).toISOString(),
      recurrence: { ...weekly.recurrence, exceptions: [monday] },
    };
    const sameDayLater = new Date(Date.parse(monday) + 5 * 3_600_000).toISOString();
    const changed = rowOf(sameDayLater, undefined, { all_day: true });
    // The exception's day has a live row: changed, not deleted.
    expect(deletedSlots(days, [changed])).toEqual([]);
  });
});

describe('planSeriesSplit: what the new series leaves out', () => {
  it('leaves out an occurrence Google keeps deleted as a cancelled row', () => {
    const cancelled = rowOf('2026-08-31T08:00:00Z', undefined, { cancelled: true });
    expect(cutOf(planSeriesSplit(weekly, CUT, [cancelled])).tail.exceptions).toEqual([
      '2026-08-31T08:00:00.000Z',
    ]);
  });

  it('leaves it out years ahead too', () => {
    // How far the rows reach is the host's to say; the rule takes them all.
    const later = rowOf('2028-08-28T08:00:00Z', undefined, { cancelled: true });
    expect(cutOf(planSeriesSplit(endless, CUT, [later])).tail.exceptions).toEqual([
      '2028-08-28T08:00:00.000Z',
    ]);
  });

  it('keeps an occurrence changed in Outlook, and deletes it from neither half', () => {
    const master = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: ['2026-09-07T08:00:00.000Z'] },
    };
    const moved = rowOf('2026-09-07T08:00:00Z', {
      start: '2026-09-07T12:00:00.000Z',
      end: '2026-09-07T13:00:00.000Z',
    });
    expect(cutOf(planSeriesSplit(master, CUT, [moved])).tail.exceptions).toEqual([]);
  });

  it('leaves out a slot once when an exception and a cancelled row both name it', () => {
    const master = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: ['2026-09-07T08:00:00.000Z'] },
    };
    const cancelled = rowOf('2026-09-07T08:00:00Z', undefined, { cancelled: true });
    expect(cutOf(planSeriesSplit(master, CUT, [cancelled])).tail.exceptions).toEqual([
      '2026-09-07T08:00:00.000Z',
    ]);
  });

  it('still leaves out a plain exception, and nothing before the cut', () => {
    const master = {
      ...weekly,
      recurrence: {
        ...weekly.recurrence,
        exceptions: ['2026-08-10T08:00:00.000Z', '2026-09-07T08:00:00.000Z'],
      },
    };
    expect(cutOf(planSeriesSplit(master, CUT, [])).tail.exceptions).toEqual([
      '2026-09-07T08:00:00.000Z',
    ]);
  });
});

describe('newSeriesRecurrence: a whole series written as a new one (224, 259)', () => {
  /** Mondays at 08:00 UTC from 3 August, ten times: the 10 August deleted, the
   *  17 August changed in Outlook (Exchange lists its slot and keeps its row),
   *  the 7 September deleted. */
  const exchange = {
    ...weekly,
    recurrence: {
      ...weekly.recurrence,
      exceptions: ['2026-08-10T08:00:00Z', '2026-08-17T08:00:00Z', '2026-09-07T08:00:00Z'],
    },
  };
  const changed = rowOf('2026-08-17T08:00:00Z', {
    start: '2026-08-17T10:00:00.000Z',
    end: '2026-08-17T11:00:00.000Z',
  });

  it('carries the deleted occurrences as spelled, and brings a changed one back at its time', () => {
    expect(newSeriesRecurrence(exchange, [changed], false)).toEqual({
      ...exchange.recurrence,
      exceptions: ['2026-08-10T08:00:00Z', '2026-09-07T08:00:00Z'],
    });
  });

  it("carries an occurrence Google keeps deleted as a cancelled row, and no other series' rows", () => {
    const cancelled = rowOf('2026-08-24T08:00:00Z', undefined, { cancelled: true });
    const elsewhere = rowOf('2026-08-31T08:00:00Z', undefined, { cancelled: true }, 'ev-2');
    expect(newSeriesRecurrence(weekly, [cancelled, elsewhere], false)?.exceptions).toEqual([
      '2026-08-24T08:00:00.000Z',
    ]);
  });

  it('keeps an exception that names no occurrence of the rule, as before: it deletes nothing', () => {
    const stray = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: ['2026-08-12T08:00:00Z'] },
    };
    expect(newSeriesRecurrence(stray, [], false)?.exceptions).toEqual(['2026-08-12T08:00:00Z']);
  });

  it('keeps every deletion of a rule the expander cannot read', () => {
    // RFC 7529's RSCALE, kept verbatim from a CalDAV calendar.
    const unread = {
      ...weekly,
      recurrence: {
        ...weekly.recurrence,
        rrule: 'RSCALE=GREGORIAN;FREQ=WEEKLY;BYDAY=MO',
        exceptions: ['2026-08-10T08:00:00Z', '2026-08-17T08:00:00Z'],
      },
    };
    expect(newSeriesRecurrence(unread, [], false)?.exceptions).toEqual([
      '2026-08-10T08:00:00Z',
      '2026-08-17T08:00:00Z',
    ]);
  });

  it("keeps a deleted first occurrence beside a row of the series' before its start", () => {
    // Another client moved the series' start later and left a row behind.
    const deletedFirst = {
      ...weekly,
      recurrence: {
        ...weekly.recurrence,
        exceptions: ['2026-08-03T08:00:00Z', '2026-08-10T08:00:00Z'],
      },
    };
    const before = rowOf('2026-07-27T08:00:00Z');
    expect(newSeriesRecurrence(deletedFirst, [before], false)?.exceptions).toEqual([
      '2026-08-03T08:00:00Z',
      '2026-08-10T08:00:00Z',
    ]);
  });

  it('keeps the deleted first occurrence of a series that starts off its own rule', () => {
    // Made on a Monday, repeating on Wednesdays: providers show the Monday too.
    const offRule = {
      ...weekly,
      recurrence: {
        ...weekly.recurrence,
        rrule: 'FREQ=WEEKLY;BYDAY=WE;COUNT=5',
        exceptions: ['2026-08-03T08:00:00Z', '2026-08-12T08:00:00Z'],
      },
    };
    expect(newSeriesRecurrence(offRule, [], false)?.exceptions).toEqual([
      '2026-08-03T08:00:00Z',
      '2026-08-12T08:00:00Z',
    ]);
  });

  it('keeps the rule as written and the zone as stored', () => {
    const zoned = {
      ...exchange,
      recurrence: {
        ...exchange.recurrence,
        rrule: 'RRULE:FREQ=WEEKLY;COUNT=10',
      },
      tzid: 'Europe/Berlin',
    };
    const written = newSeriesRecurrence(zoned, [changed], false);
    expect(written?.rrule).toBe('RRULE:FREQ=WEEKLY;COUNT=10');
    // The zone stays the event's (T1): the repeat carries none of its own.
    expect(written).not.toHaveProperty('tzid');
  });

  it('leaves an appointment without a rule as it is', () => {
    const single = { ...weekly, recurrence: null };
    expect(newSeriesRecurrence(single, [], false)).toBeNull();
  });

  it('refuses an occurrence in place of the series, before anything is written', () => {
    const occurrence = {
      ...exchange,
      id: 'ev-1@2026-08-24T08:00:00.000Z',
      series_id: 'ev-1',
      occurrence_start: '2026-08-24T08:00:00.000Z',
    };
    expect(() => newSeriesRecurrence(occurrence, [changed], false)).toThrow();
    const override = { ...exchange, id: 'ev-1::rid::2026-08-17T08:00:00Z' };
    expect(() => newSeriesRecurrence(override, [changed], false)).toThrow();
  });

  it('asNewSeries keeps no exception for a row: the new series owns none', () => {
    const plan = wholeOf(planSeriesSplit(exchange, exchange.start, [changed]));
    expect(plan.standing).toEqual(['2026-08-17T08:00:00Z']);
    expect(asNewSeries(plan).standing).toEqual([]);
    expect(asNewSeries(plan).deleted).toEqual(plan.deleted);
  });
});

describe('firstOccurrenceFrom with the series\' rows (decision 141)', () => {
  it('finds an occurrence changed in Outlook on the cut day, by its slot', () => {
    // Exchange lists its slot among the exceptions; it is there all the same.
    // Read from the exceptions alone, the copy was cut a week late and kept
    // its old content on the cut day.
    const copy = {
      ...weekly,
      recurrence: { ...weekly.recurrence, exceptions: [CUT] },
    };
    const moved = rowOf('2026-08-24T08:00:00Z', {
      start: '2026-08-24T10:00:00.000Z',
      end: '2026-08-24T11:00:00.000Z',
    });
    expect(firstOccurrenceFrom(copy, CUT, [moved])).toBe(CUT);
  });

  it('passes over an occurrence Google keeps deleted as a cancelled row', () => {
    const cancelled = rowOf('2026-08-24T08:00:00Z', undefined, { cancelled: true });
    expect(firstOccurrenceFrom(weekly, CUT, [cancelled])).toBe('2026-08-31T08:00:00.000Z');
  });

  it('leaves the rows of other series alone', () => {
    const other = rowOf('2026-08-24T08:00:00Z', undefined, { cancelled: true }, 'ev-10');
    expect(firstOccurrenceFrom(weekly, CUT, [other])).toBe(CUT);
  });
});

describe('firstOccurrenceFrom', () => {
  it('is the cutoff itself when the series has an occurrence there', () => {
    expect(firstOccurrenceFrom(weekly, '2026-08-24T08:00:00.000Z', [])).toBe(
      '2026-08-24T08:00:00.000Z',
    );
  });

  it('is the occurrence already RUNNING at the cutoff, not the next one', () => {
    // Copies of one appointment often start a little apart — the work copy at
    // 09:00, the private one at 08:45 for the walk over. Selected by start
    // alone, the copy already under way at the cutoff counted as past and was
    // cut a whole period late: today stayed as it was and next week carried
    // the change.
    const startsEarlier = {
      ...weekly,
      start: '2026-08-03T07:45:00.000Z',
      end: '2026-08-03T09:00:00.000Z',
    };
    expect(firstOccurrenceFrom(startsEarlier, '2026-08-24T08:00:00.000Z', [])).toBe(
      '2026-08-24T07:45:00.000Z',
    );
  });

  it('is the copy own next occurrence when the patterns differ', () => {
    // The other copy of the same appointment runs FORTNIGHTLY, so it has
    // nothing on the cutoff day — its "and all following" starts a week later.
    const fortnightly = {
      ...weekly,
      recurrence: { ...weekly.recurrence, rrule: 'FREQ=WEEKLY;INTERVAL=2;COUNT=10' },
    };
    expect(firstOccurrenceFrom(fortnightly, '2026-08-24T08:00:00.000Z', [])).toBe(
      '2026-08-31T08:00:00.000Z',
    );
  });

  it('finds an occurrence years out', () => {
    // A three-yearly series has nothing within any horizon short enough to keep
    // the common case cheap — and "nothing" is not harmless here: it tells the
    // carry this copy has no appointment left, and the copy is reported as one
    // it could not carry to.
    const everyThreeYears = {
      ...weekly,
      recurrence: { ...weekly.recurrence, rrule: 'FREQ=YEARLY;INTERVAL=3;COUNT=5' },
    };
    expect(firstOccurrenceFrom(everyThreeYears, '2026-08-24T08:00:00.000Z', [])).toBe(
      '2029-08-03T08:00:00.000Z',
    );
  });

  it('is nothing when the series has already ended', () => {
    const short = {
      ...weekly,
      recurrence: { ...weekly.recurrence, rrule: 'FREQ=WEEKLY;COUNT=2' },
    };
    expect(firstOccurrenceFrom(short, '2026-08-24T08:00:00.000Z', [])).toBeNull();
  });

  it('treats a single event as its own only occurrence', () => {
    const single = { ...weekly, recurrence: null };
    expect(firstOccurrenceFrom(single, '2026-08-03T08:00:00.000Z', [])).toBe(
      '2026-08-03T08:00:00.000Z',
    );
    expect(firstOccurrenceFrom(single, '2026-08-24T08:00:00.000Z', [])).toBeNull();
  });
});

describe('pairedOccurrence: the copy occurrence that stands for a changed one (K9 to K11)', () => {
  it('is the occurrence at the slot, with no row where only the rule names it', () => {
    expect(pairedOccurrence(weekly, CUT, [], false)).toEqual({ slot: CUT, row: null });
  });

  it('is a copy own occurrence a little apart, at its own slot', () => {
    // 08:45 for the walk over, against 09:00: one appointment.
    const startsEarlier = {
      ...weekly,
      start: '2026-08-03T07:45:00.000Z',
      end: '2026-08-03T09:00:00.000Z',
    };
    expect(pairedOccurrence(startsEarlier, CUT, [], false)).toEqual({
      slot: '2026-08-24T07:45:00.000Z',
      row: null,
    });
  });

  it('pairs less than twelve hours apart, not twelve', () => {
    const at = (time: string) => ({
      ...weekly,
      start: `2026-08-03T${time}.000Z`,
      end: `2026-08-03T${time}.000Z`,
    });
    expect(pairedOccurrence(at('19:59:59'), CUT, [], false)?.slot).toBe('2026-08-24T19:59:59.000Z');
    expect(pairedOccurrence(at('20:00:00'), CUT, [], false)).toBeNull();
  });

  it('takes the nearer, and the earlier of two as near', () => {
    const twiceADay = {
      ...weekly,
      start: '2026-08-03T02:00:00.000Z',
      end: '2026-08-03T03:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY;BYHOUR=2,14;BYMINUTE=0;BYSECOND=0', exceptions: [] },
    };
    expect(pairedOccurrence(twiceADay, CUT, [], false)?.slot).toBe('2026-08-24T02:00:00.000Z');
    expect(pairedOccurrence(twiceADay, '2026-08-24T09:00:00.000Z', [], false)?.slot).toBe(
      '2026-08-24T14:00:00.000Z',
    );
  });

  it('is nothing on another pattern, or where the occurrence is deleted', () => {
    const fortnightly = {
      ...weekly,
      recurrence: { ...weekly.recurrence, rrule: 'FREQ=WEEKLY;INTERVAL=2;COUNT=10' },
    };
    expect(pairedOccurrence(fortnightly, CUT, [], false)).toBeNull();
    const cancelled = rowOf('2026-08-24T08:00:00Z', undefined, { cancelled: true });
    expect(pairedOccurrence(weekly, CUT, [cancelled], false)).toBeNull();
    const skipped = { ...weekly, recurrence: { ...weekly.recurrence, exceptions: [CUT] } };
    expect(pairedOccurrence(skipped, CUT, [], false)).toBeNull();
  });

  it('names the row the provider keeps for an occurrence changed before, by its slot', () => {
    // Outlook moved it to 10:00 and Exchange lists its slot among the
    // exceptions; it is there all the same, at its slot (decision 141).
    const copy = { ...weekly, recurrence: { ...weekly.recurrence, exceptions: [CUT] } };
    const moved = rowOf('2026-08-24T08:00:00Z', {
      start: '2026-08-24T10:00:00.000Z',
      end: '2026-08-24T11:00:00.000Z',
    });
    const other = rowOf('2026-08-24T08:00:00Z', undefined, {}, 'ev-10');
    expect(pairedOccurrence(copy, CUT, [other, moved], false)).toEqual({ slot: CUT, row: moved });
  });

  it('is nothing for a single, or a slot that names no instant', () => {
    expect(pairedOccurrence({ ...weekly, recurrence: null }, CUT, [], false)).toBeNull();
    expect(pairedOccurrence(weekly, 'irgendwann', [], false)).toBeNull();
  });

  it('is nothing where the occurrence is deleted, though a neighbour is near', () => {
    // Twice a day, 08:00 and 19:00: with Monday's 08:00 deleted, its evening
    // 11 hours later is another appointment, not its stand-in (K11).
    const twiceADay = {
      ...weekly,
      recurrence: { rrule: 'FREQ=DAILY;BYHOUR=8,19;BYMINUTE=0;BYSECOND=0', exceptions: [CUT] },
    };
    expect(pairedOccurrence(twiceADay, CUT, [], false)).toBeNull();
    const cancelled = rowOf('2026-08-24T08:00:00Z', undefined, { cancelled: true });
    expect(
      pairedOccurrence(
        { ...twiceADay, recurrence: { ...twiceADay.recurrence, exceptions: [] } },
        CUT,
        [cancelled],
        false,
      ),
    ).toBeNull();
  });

  it('is nothing after the series ended', () => {
    const ended = { ...weekly, recurrence: { ...weekly.recurrence, rrule: 'FREQ=WEEKLY;UNTIL=20260818T000000Z' } };
    expect(pairedOccurrence(ended, CUT, [], false)).toBeNull();
  });

  it('pairs a series of days with a time of day by the day, whatever its hour', () => {
    // Monday 24 August at 15:00 on this device: the all-day copy's Monday,
    // not Tuesday, whose midnight is nearer.
    const local = (day: number, hour = 0) => new Date(2026, 7, day, hour).toISOString();
    const allDay = {
      ...weekly,
      start: local(3),
      end: local(4),
      all_day: true,
      recurrence: { rrule: 'FREQ=DAILY;COUNT=60', exceptions: [] as string[] },
    };
    expect(pairedOccurrence(allDay, local(24, 15), [], false)?.slot).toBe(local(24));
    expect(pairedOccurrence(allDay, local(24, 1), [], false)?.slot).toBe(local(24));
    // And a series with times of day against a changed day: its occurrence
    // that day, even late in it.
    const evening = {
      ...weekly,
      start: local(3, 20),
      end: local(3, 21),
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] as string[] },
    };
    expect(pairedOccurrence(evening, local(24), [], true)?.slot).toBe(local(24, 20));
    expect(pairedOccurrence(evening, local(25), [], true)).toBeNull();
  });
});

describe('seriesFromCut', () => {
  it('is the master itself at the first occurrence', () => {
    const plan = wholeOf(planSeriesSplit(weekly, weekly.start, []));
    const series = seriesFromCut(weekly, plan, weekly.start);
    expect(series.start).toBe(weekly.start);
    expect(series.end).toBe(weekly.end);
    expect(series.recurrence).toEqual(weekly.recurrence);
    expect(series.tzid ?? null).toBe(weekly.tzid ?? null);
  });

  it('starts where the series is first seen, with the COUNT that is left', () => {
    const bothGone = {
      ...weekly,
      recurrence: {
        ...weekly.recurrence,
        exceptions: ['2026-08-03T08:00:00.000Z', '2026-08-10T08:00:00.000Z'],
      },
    };
    const cut = '2026-08-17T08:00:00.000Z';
    const series = seriesFromCut(bothGone, wholeOf(planSeriesSplit(bothGone, cut, [])), cut);
    expect(series.start).toBe(cut);
    expect(series.end).toBe('2026-08-17T09:00:00.000Z');
    expect(series.recurrence).toEqual({
      rrule: 'FREQ=WEEKLY;COUNT=8',
      exceptions: [],
    });
    expect(series.tzid).toBe(null);
  });
});

describe('ruleFromCut', () => {
  it('leaves what is left of a COUNT counted from the first occurrence', () => {
    expect(ruleFromCut('FREQ=WEEKLY;INTERVAL=2;COUNT=10', 4)).toBe(
      'FREQ=WEEKLY;INTERVAL=2;COUNT=6',
    );
    expect(ruleFromCut('RRULE:FREQ=DAILY;COUNT=3', 5)).toBe('FREQ=DAILY;COUNT=1');
    expect(ruleFromCut('FREQ=WEEKLY;UNTIL=20261231T235959Z', 4)).toBe(
      'FREQ=WEEKLY;UNTIL=20261231T235959Z',
    );
  });
});

describe('occurrenceOfSeries', () => {
  it('is the occurrence at the slot, shaped as the views expand it', () => {
    const occ = occurrenceOfSeries(weekly, '2026-08-24T08:00:00.000Z');
    expect(occ).toMatchObject({
      id: 'ev-1@2026-08-24T08:00:00.000Z',
      series_id: 'ev-1',
      occurrence_start: '2026-08-24T08:00:00.000Z',
      start: '2026-08-24T08:00:00.000Z',
      end: '2026-08-24T09:00:00.000Z',
      recurrence: weekly.recurrence,
    });
  });
});

describe('occurrenceOfSeries on a series of days', () => {
  it('opens on the day the slot names, however it was spelled', () => {
    // Decision 95: another writer may spell the day hours off this device's
    // local midnight. The occurrence opens on the series' own day, as the
    // views show it — not a day early west of Greenwich.
    const localMidnight = (y: number, m: number, d: number) =>
      new Date(y, m - 1, d).toISOString();
    const days = {
      ...weekly,
      all_day: true,
      start: localMidnight(2026, 8, 3),
      end: localMidnight(2026, 8, 4),
    };
    const day = new Date(2026, 7, 24).getTime();
    for (const offsetHours of [-5, 0, 5]) {
      const spelled = new Date(day + offsetHours * 3_600_000).toISOString();
      expect(occurrenceOfSeries(days, spelled).start).toBe(localMidnight(2026, 8, 24));
    }
  });
});

describe('readSeriesRows', () => {
  const own = { ...weekly, id: 'ev-1::rid::2026-08-03T08:00:00.000Z', recurrence: null };

  it("asks for the series by its id, and passes on how far the rows reach", async () => {
    const asked: unknown[] = [];
    const reach = {
      kind: 'window' as const,
      start: '2026-06-01T00:00:00Z',
      end: '2027-09-01T00:00:00Z',
    };
    const answer = await readSeriesRows({ ...weekly, calendar_id: 'cal' }, async (request) => {
      asked.push(request);
      return { rows: [own], reach };
    });
    expect(answer).toEqual({ rows: [own], reach });
    expect(asked).toEqual([{ calendar_id: 'cal', series_id: 'ev-1' }]);
  });

  it('reads nothing for an event without a rule', async () => {
    const read = vi.fn();
    const answer = await readSeriesRows({ ...weekly, recurrence: null, calendar_id: 'cal' }, read);
    expect(read).not.toHaveBeenCalled();
    expect(answer).toEqual({ rows: [], reach: { kind: 'complete' } });
  });
});

describe('thisAndFutureDeletedKey', () => {
  it('says the whole series went when nothing came before', () => {
    expect(thisAndFutureDeletedKey('deleted', false)).toBe(
      'dialogs.event.thisAndFutureDeletedWhole',
    );
    expect(thisAndFutureDeletedKey('deleted', true)).toBe(
      'dialogs.event.thisAndFutureCancelledWhole',
    );
    expect(thisAndFutureDeletedKey('truncated', false)).toBe(
      'dialogs.event.thisAndFutureDeleted',
    );
    expect(thisAndFutureDeletedKey('truncated', true)).toBe(
      'dialogs.event.thisAndFutureCancelled',
    );
  });
});

describe('writeSeriesSplit', () => {
  /** A host error, as both surfaces hand it over. */
  const coded = (code: string, message: string) => ({ code, message });
  /** Nothing waits of the series. */
  const settle = async () => undefined;

  it('writes nothing where something still waits of the series', async () => {
    const waits = coreError(Facts.refused('earlier-change-waits', 'question', 'conflict'));
    const io = {
      settle: vi.fn(async () => {
        throw waits;
      }),
      createTail: vi.fn(async () => ({ id: 'tail' })),
      truncate: vi.fn(async () => undefined),
      removeTail: vi.fn(async () => undefined),
    };
    await expect(writeSeriesSplit(io, plan)).rejects.toBe(waits);
    expect(io.createTail).not.toHaveBeenCalled();
    expect(io.truncate).not.toHaveBeenCalled();
    expect(io.removeTail).not.toHaveBeenCalled();
  });

  it('refuses a series with nothing before the cutoff, and writes nothing', async () => {
    // The type refuses it already; this is the plan that got past it.
    const io = {
      settle: vi.fn(async () => undefined),
      createTail: vi.fn(async () => ({ id: 'tail' })),
      truncate: vi.fn(async () => undefined),
      removeTail: vi.fn(async () => undefined),
    };
    const whole = planSeriesSplit(weekly, weekly.start, []);
    await expect(writeSeriesSplit(io, whole as SeriesCutPlan)).rejects.toThrow();
    expect(io.createTail).not.toHaveBeenCalled();
    expect(io.truncate).not.toHaveBeenCalled();
  });

  const plan: SeriesCutPlan = {
    kind: 'cut',
    headRule: 'FREQ=WEEKLY;UNTIL=20260824T075959Z',
    tail: { rrule: 'FREQ=WEEKLY;COUNT=7', exceptions: [], tzid: null },
    occurrencesBefore: 3,
    deleted: [],
    standing: [],
  };

  /** Runs a split whose truncate fails with `failure`; says what happened. */
  async function truncateFailsWith(
    failure: unknown,
    removal: () => Promise<unknown> = async () => undefined,
  ) {
    const removeTail = vi.fn(removal);
    let caught: unknown = null;
    let written: unknown = null;
    try {
      written = await writeSeriesSplit(
        {
          settle,
          createTail: async () => ({ id: 'tail' }),
          truncate: async () => {
            throw failure;
          },
          removeTail,
        },
        plan,
      );
    } catch (err) {
      caught = err;
    }
    return { caught, written, removeTail };
  }

  it('creates the tail first, then truncates (136)', async () => {
    // The other order lost data: a truncate that landed and a tail that did
    // not left the series ending at the cutoff, and putting the head back
    // restored only its rule.
    const order: string[] = [];
    const created = await writeSeriesSplit(
      {
        settle,
        createTail: async (rec) => {
          order.push(`create:${rec.rrule}`);
          return { id: 'tail' };
        },
        truncate: async (rule) => {
          order.push(`truncate:${rule}`);
        },
        removeTail: async () => {
          order.push('remove');
        },
      },
      plan,
    );
    expect(created).toEqual({ tail: { id: 'tail' }, headCut: 'done' });
    expect(order).toEqual([
      'create:FREQ=WEEKLY;COUNT=7',
      'truncate:FREQ=WEEKLY;UNTIL=20260824T075959Z',
    ]);
  });

  it('writes nothing more when the tail cannot be created', async () => {
    const truncate = vi.fn(async () => undefined);
    const removeTail = vi.fn(async () => undefined);
    let caught: unknown = null;
    try {
      await writeSeriesSplit(
        {
          settle,
          createTail: async () => {
            throw new Error('the server said no');
          },
          truncate,
          removeTail,
        },
        plan,
      );
    } catch (err) {
      caught = err;
    }
    expect((caught as Error).message).toBe('the server said no');
    expect(truncate).not.toHaveBeenCalled();
    expect(removeTail).not.toHaveBeenCalled();
    // The calendar is as it was.
    expect(seriesMaybeShownTwice(caught)).toBe(false);
  });

  it('deletes the tail again when the truncate was refused', async () => {
    // A conflict, a missing right: the truncate changed nothing, so deleting
    // the series just created leaves the calendar exactly as it was.
    for (const refused of [
      coded('conflict', 'the series changed on the server'),
      coded('forbidden', 'read-only calendar'),
      coded('invalid_input', 'no rule'),
      // A refusal says so whatever kind carried it: an unknown identity
      // travels as a network error, but no request went out.
      coreError(Facts.refused('identity-unknown', 'me@example.org', 'network')),
    ]) {
      const { caught, removeTail } = await truncateFailsWith(refused);
      expect(caught, refused.message).toBe(refused);
      expect(removeTail, refused.message).toHaveBeenCalledWith({ id: 'tail' });
      expect(seriesMaybeShownTwice(caught), refused.message).toBe(false);
    }
  });

  it('keeps both when the truncate may have landed, and counts the tail written (144, 145)', async () => {
    // The answer may be lost after the provider cut the series. Deleting the
    // tail then would leave the series ending at the cutoff after all; and
    // throwing would invite the caller to write the tail a second time.
    for (const unsure of [
      coded('network', 'connection reset'),
      coded('protocol', 'unreadable answer'),
      coded('internal', 'cache write failed'),
      new Error('Call to function has been rejected.'),
      'offline',
    ]) {
      const { caught, written, removeTail } = await truncateFailsWith(unsure);
      expect(caught).toBeNull();
      expect(removeTail).not.toHaveBeenCalled();
      expect(written).toEqual({ tail: { id: 'tail' }, headCut: 'unsure', failure: unsure });
    }
  });

  it('marks it when the tail cannot be deleted again', async () => {
    const refused = coded('conflict', 'the series changed on the server');
    const { caught, removeTail } = await truncateFailsWith(refused, async () => {
      throw new Error('and the delete failed as well');
    });
    expect(removeTail).toHaveBeenCalledOnce();
    // The failure the user is waiting to hear about, not the repair's.
    expect(caught).toBe(refused);
    expect(seriesMaybeShownTwice(caught)).toBe(true);
  });

  it('counts the tail written where the truncate got no connection, nor its deletion', async () => {
    // It stands, so what is kept with it here is kept: its private reminders,
    // its colour, its group.
    const unreached = coreError(Facts.unreached('no route'));
    const { caught, written, removeTail } = await truncateFailsWith(unreached, async () => {
      throw coreError(Facts.unreached('no route'));
    });
    expect(removeTail).toHaveBeenCalledOnce();
    expect(caught).toBeNull();
    expect(written).toEqual({ tail: { id: 'tail' }, headCut: 'unsure', failure: unreached });
    // Back in time for the deletion: nothing stands twice.
    const back = await truncateFailsWith(unreached);
    expect(back.caught).toBe(unreached);
    expect(seriesTailRemoved(back.caught)).toBe(true);
    // Back, but the answer to the deletion was lost: the new series may be gone,
    // so nothing is kept with it.
    const lost = await truncateFailsWith(unreached, async () => {
      throw coded('network', 'timed out');
    });
    expect(lost.written).toBeNull();
    expect(lost.caught).toBe(unreached);
  });

  it('marks a new series the provider could neither complete nor delete again, and cuts nothing (203, 210)', async () => {
    const truncate = vi.fn(async () => undefined);
    const removeTail = vi.fn(async () => undefined);
    const leftover = coreError(Facts.createdMayStand('no-occurrence', { invited: true }));
    let caught: unknown = null;
    try {
      await writeSeriesSplit(
        {
          settle,
          createTail: async () => {
            throw leftover;
          },
          truncate,
          removeTail,
        },
        plan,
      );
    } catch (err) {
      caught = err;
    }
    expect(caught).toBe(leftover);
    // It may stand beside the old series, which runs on uncut; the adapter
    // already tried to delete it, so nothing here touches either.
    expect(seriesMaybeShownTwice(caught)).toBe(true);
    expect(seriesTailMayStand(caught)).toBe(true);
    expect(truncate).not.toHaveBeenCalled();
    expect(removeTail).not.toHaveBeenCalled();
  });

  it('leaves a new series the provider took back again as nothing changed', async () => {
    const truncate = vi.fn(async () => undefined);
    const takenBack = coreError(Facts.deletionsNotKept('no-occurrence'));
    let caught: unknown = null;
    try {
      await writeSeriesSplit(
        {
          settle,
          createTail: async () => {
            throw takenBack;
          },
          truncate,
          removeTail: async () => undefined,
        },
        plan,
      );
    } catch (err) {
      caught = err;
    }
    expect(caught).toBe(takenBack);
    expect(seriesMaybeShownTwice(caught)).toBe(false);
    expect(seriesTailMayStand(caught)).toBe(false);
    expect(seriesTailRemoved(caught)).toBe(false);
    expect(truncate).not.toHaveBeenCalled();
  });

  it('marks a refused cut whose new series was deleted again, so its invitees are told (212)', async () => {
    const refused = coded('conflict', 'the series changed on the server');
    const { caught } = await truncateFailsWith(refused);
    expect(caught).toBe(refused);
    expect(seriesTailRemoved(caught)).toBe(true);
    expect(seriesTailMayStand(caught)).toBe(false);
    // Not deleted after all: it may show twice instead.
    const stuck = coded('conflict', 'the series changed on the server');
    const { caught: left } = await truncateFailsWith(stuck, async () => {
      throw new Error('and the delete failed as well');
    });
    expect(seriesTailRemoved(left)).toBe(false);
    expect(seriesMaybeShownTwice(left)).toBe(true);
    expect(seriesTailMayStand(left)).toBe(false);
  });

  it('marks a refusal that is no object on an error of its own', async () => {
    // A core error's message thrown bare, without the host's object.
    const bare = JSON.stringify(Facts.refused('server-refused', 'quota'));
    const { caught } = await truncateFailsWith(bare, async () => {
      throw new Error('and the delete failed as well');
    });
    expect((caught as Error).message).toBe(bare);
    expect(seriesMaybeShownTwice(caught)).toBe(true);
  });
});

describe('cutoffDay', () => {
  it('names the day the occurrence is on, in the reader language', () => {
    // Half past midnight local time: the UTC day may be the one before.
    const iso = new Date(2026, 7, 24, 0, 30).toISOString();
    expect(cutoffDay(iso, 'de')).toBe('24. August 2026');
    expect(cutoffDay(iso, 'en')).toBe('August 24, 2026');
  });

  it('keeps what it cannot read', () => {
    expect(cutoffDay('not a date', 'de')).toBe('not a date');
  });
});

// The composition the two carry dialogs run for `scope: 'future'`. It is UI
// code in both of them, so this is where the SEQUENCE is pinned down: the copy
// is cut at its OWN next occurrence, the tail carries only what changed, and
// everything that belongs to the copy stays with it.
describe('carrying a future edit to another copy', () => {
  /** The copy in the private calendar: same appointment, its own series, and a
   *  reminder that is the whole reason the copy exists. */
  const copy = {
    id: 'ev-private',
    calendar_id: 'private',
    title: 'Wochenplanung',
    start: '2026-08-03T08:00:00.000Z',
    end: '2026-08-03T09:00:00.000Z',
    all_day: false,
    location: 'Raum 3',
    description: null,
    reminders: ['-PT30M'],
    color_label: 'blue',
    recurrence: {
      rrule: 'FREQ=WEEKLY;COUNT=10',
      exceptions: [] as string[],
    },
    tzid: null as string | null,
  };

  /** What the two dialogs do, in the order they do it. */
  async function carryFuture(
    current: Omit<typeof copy, 'recurrence'> & {
      recurrence: (typeof copy)['recurrence'] | null;
    },
    cutoffIso: string,
    before: {
      title: string;
      start: string;
      end: string;
      all_day: boolean;
      location: string | null;
      description: string | null;
    },
    after: {
      title: string;
      start: string;
      end: string;
      all_day: boolean;
      location: string | null;
      description: string | null;
    },
    changed: ('title' | 'start' | 'end' | 'all_day' | 'location' | 'description')[],
    /** The copy's own provider-kept rows, read first, as the dialogs do. */
    rows: RecurringRow[] = [],
  ): Promise<{
    /** Where this copy is cut. */
    anchorIso: string;
    /** The row the tail (or the single event) is written with. */
    row: typeof current;
    /** False when the copy is updated in place, not split: a single event, or
     *  a series with nothing before its cut point (decision 118). */
    split: boolean;
    headRule: string | null;
    tailRule: string | null;
    /** The whole recurrence the tail (or the rewritten copy) is written with. */
    tailRecurrence: TailRecurrence | null;
  } | null> {
    const anchorIso = firstOccurrenceFrom(current, cutoffIso, rows);
    if (anchorIso == null) return null;
    const row = futureCarryRow(current, anchorIso, before, after, changed);
    // These fixtures all carry readable instants; a null here would be the
    // test's own mistake, not the rule's.
    if (row == null) throw new Error('the fixture has an unreadable cut point');
    const plan = planSeriesSplit(current, anchorIso, rows);
    if (plan == null) {
      return {
        anchorIso,
        row,
        split: false,
        headRule: null,
        tailRule: null,
        tailRecurrence: null,
      };
    }
    const tailRecurrence = tailRecurrenceFor({
      endsByDate: false,
      master: current,
      cutoffIso: anchorIso,
      plan,
      tail: { start: row.start, all_day: row.all_day },
    });
    if (plan.kind === 'whole') {
      return {
        anchorIso,
        row,
        split: false,
        headRule: null,
        tailRule: plan.tail.rrule,
        tailRecurrence,
      };
    }
    let headRule: string | null = null;
    let tailRule: string | null = null;
    await writeSeriesSplit(
      {
        settle: async () => undefined,
        truncate: async (rule) => {
          headRule = rule;
        },
        createTail: async () => {
          tailRule = tailRecurrence?.rrule ?? null;
          return { id: 'ev-private-tail' };
        },
        removeTail: async () => undefined,
      },
      plan,
    );
    return { anchorIso, row, split: true, headRule, tailRule, tailRecurrence };
  }

  /** The anchor's occurrence as it stood before the edit. */
  const stood = {
    title: 'Wochenplanung',
    start: '2026-08-24T08:00:00.000Z',
    end: '2026-08-24T09:00:00.000Z',
    all_day: false,
    location: 'Raum 3',
    description: null,
  };
  /** …and after it was moved an hour later. */
  const movedAnHourLater = {
    ...stood,
    start: '2026-08-24T09:00:00.000Z',
    end: '2026-08-24T10:00:00.000Z',
  };

  it('cuts a copy at its occurrence changed in Outlook, not a week later (141)', async () => {
    // The copy's own cut-day occurrence was changed in Outlook: its slot is
    // among the exceptions, and a row stands in it. Read with the rows, the
    // copy is cut there, and that day carries the change.
    const changedThere = {
      ...copy,
      recurrence: { ...copy.recurrence, exceptions: ['2026-08-24T08:00:00.000Z'] },
    };
    const moved: RecurringRow = {
      id: 'ev-private::rid::2026-08-24T08:00:00Z',
      start: '2026-08-24T10:00:00.000Z',
      end: '2026-08-24T11:00:00.000Z',
      all_day: false,
      recurrence: null,
    };
    const result = await carryFuture(
      changedThere,
      '2026-08-24T08:00:00.000Z',
      stood,
      movedAnHourLater,
      ['start', 'end'],
      [moved],
    );
    expect(result?.anchorIso).toBe('2026-08-24T08:00:00.000Z');
    expect(result?.headRule).toContain('UNTIL=20260824T075959Z');
  });

  it('cuts the copy series and hands the tail the change, not the copy own life', async () => {
    const result = await carryFuture(
      copy,
      '2026-08-24T08:00:00.000Z',
      stood,
      movedAnHourLater,
      ['start', 'end'],
    );
    expect(result?.split).toBe(true);
    expect(result?.headRule).toContain('UNTIL=20260824T075959Z');
    expect(result?.tailRule).toBe('FREQ=WEEKLY;COUNT=7');
    // The move travelled…
    expect(result?.row.start).toBe('2026-08-24T09:00:00.000Z');
    // …and everything that makes this copy a copy stayed.
    expect(result?.row.reminders).toEqual(['-PT30M']);
    expect(result?.row.color_label).toBe('blue');
    expect(result?.row.calendar_id).toBe('private');
  });

  it('rewrites a copy in place when nothing of it comes before its cut point', async () => {
    // The copy starts on the day the anchor was cut: cutting it would leave a
    // head that ends before it starts, hidden and still ringing (118).
    const startsAtTheCut = {
      ...copy,
      start: '2026-08-24T08:00:00.000Z',
      end: '2026-08-24T09:00:00.000Z',
    };
    const result = await carryFuture(
      startsAtTheCut,
      '2026-08-24T08:00:00.000Z',
      stood,
      movedAnHourLater,
      ['start', 'end'],
    );
    expect(result?.split).toBe(false);
    expect(result?.headRule).toBeNull();
    expect(result?.tailRule).toBe('FREQ=WEEKLY;COUNT=10');
    expect(result?.row.start).toBe('2026-08-24T09:00:00.000Z');
  });

  it('cuts a differently-patterned copy at its own next occurrence', async () => {
    // The private copy runs fortnightly: it has nothing on the day the work
    // series was split, so "and all following" starts at ITS next one.
    const fortnightly = {
      ...copy,
      recurrence: { ...copy.recurrence, rrule: 'FREQ=WEEKLY;INTERVAL=2;COUNT=10' },
    };
    const result = await carryFuture(
      fortnightly,
      '2026-08-24T08:00:00.000Z',
      stood,
      { ...stood, title: 'Wochenplanung kurz' },
      ['title'],
    );
    expect(result?.anchorIso).toBe('2026-08-31T08:00:00.000Z');
    // A title-only edit must not drag the copy to the anchor's instants.
    expect(result?.row.start).toBe('2026-08-31T08:00:00.000Z');
    expect(result?.row.title).toBe('Wochenplanung kurz');
    expect(result?.headRule).toContain('UNTIL=20260831T075959Z');
  });

  it('moves a differently-patterned copy BY the edit, not TO the anchor instant', async () => {
    // The bug this pins down: the head was cut at the copy's own occurrence
    // (08-31) while the tail was created at the anchor's new instant (08-24
    // 09:00). The copy lost its real 08-31 appointment, gained one on a day it
    // never had, and every occurrence after it fell a week out of phase.
    const fortnightly = {
      ...copy,
      recurrence: { ...copy.recurrence, rrule: 'FREQ=WEEKLY;INTERVAL=2;COUNT=10' },
    };
    const result = await carryFuture(
      fortnightly,
      '2026-08-24T08:00:00.000Z',
      stood,
      movedAnHourLater,
      ['start', 'end'],
    );
    // Its own cut point, one hour later — the move, not the instant.
    expect(result?.anchorIso).toBe('2026-08-31T08:00:00.000Z');
    expect(result?.row.start).toBe('2026-08-31T09:00:00.000Z');
    expect(result?.row.end).toBe('2026-08-31T10:00:00.000Z');
    // And the head ends just before the same point, so the halves meet.
    expect(result?.headRule).toContain('UNTIL=20260831T075959Z');
  });

  it('never writes an end before its start when only the duration changed', async () => {
    // A duration-only edit puts just 'end' in `changed`. Taking the anchor's
    // end verbatim gave a misaligned copy an end a week BEFORE its start.
    const fortnightly = {
      ...copy,
      recurrence: { ...copy.recurrence, rrule: 'FREQ=WEEKLY;INTERVAL=2;COUNT=10' },
    };
    const result = await carryFuture(
      fortnightly,
      '2026-08-24T08:00:00.000Z',
      stood,
      { ...stood, end: '2026-08-24T08:30:00.000Z' },
      ['end'],
    );
    expect(result?.row.start).toBe('2026-08-31T08:00:00.000Z');
    expect(result?.row.end).toBe('2026-08-31T08:30:00.000Z');
    expect(new Date(result!.row.end).getTime()).toBeGreaterThan(
      new Date(result!.row.start).getTime(),
    );
  });

  it('moves an all-day copy in whole days and keeps its length', async () => {
    // The anchor is timed and was moved an hour; an all-day copy cannot be, and
    // an hour-long all-day event is not a thing either.
    const localMidnight = (y: number, m: number, d: number) =>
      new Date(y, m - 1, d).toISOString();
    const allDayCopy = {
      ...copy,
      all_day: true,
      start: localMidnight(2026, 8, 3),
      end: localMidnight(2026, 8, 4),
    };
    const result = await carryFuture(
      allDayCopy,
      localMidnight(2026, 8, 24),
      stood,
      movedAnHourLater,
      ['start', 'end'],
    );
    expect(result?.row.start).toBe(localMidnight(2026, 8, 24));
    expect(result?.row.end).toBe(localMidnight(2026, 8, 25));
  });

  it('leaves a copy alone when its series ends before the cutoff', async () => {
    // Nothing to carry — and the dialogs report that rather than counting it
    // as done, because a copy that silently kept its old shape is the
    // contradiction the group exists to prevent.
    const short = {
      ...copy,
      recurrence: { ...copy.recurrence, rrule: 'FREQ=WEEKLY;COUNT=2' },
    };
    expect(
      await carryFuture(short, '2026-08-24T08:00:00.000Z', stood, movedAnHourLater, [
        'start',
      ]),
    ).toBeNull();
  });

  it('updates a copy that is a single event instead of splitting it', async () => {
    // One occurrence, so "this and all following" is that one.
    const single = { ...copy, recurrence: null };
    const result = await carryFuture(
      single,
      '2026-08-03T08:00:00.000Z',
      { ...stood, start: '2026-08-03T08:00:00.000Z', end: '2026-08-03T09:00:00.000Z' },
      { ...stood, start: '2026-08-03T09:00:00.000Z', end: '2026-08-03T10:00:00.000Z' },
      ['start', 'end'],
    );
    expect(result?.split).toBe(false);
    expect(result?.row.start).toBe('2026-08-03T09:00:00.000Z');
    expect(result?.row.reminders).toEqual(['-PT30M']);
  });

  it('carries a copy\'s deletions along with a new date (152)', async () => {
    // The copy's 5th Monday is deleted; the appointment moves from Monday to
    // Tuesday from its 3rd occurrence on. The deletion keeps its place.
    const withDeletion = {
      ...copy,
      recurrence: { ...copy.recurrence, exceptions: ['2026-08-31T08:00:00.000Z'] },
    };
    const before = { ...stood, start: '2026-08-17T08:00:00.000Z', end: '2026-08-17T09:00:00.000Z' };
    const after = { ...before, start: '2026-08-18T08:00:00.000Z', end: '2026-08-18T09:00:00.000Z' };
    const result = await carryFuture(withDeletion, '2026-08-17T08:00:00.000Z', before, after, [
      'start',
      'end',
    ]);
    expect(result?.split).toBe(true);
    expect(result?.tailRecurrence?.exceptions).toEqual(['2026-09-01T08:00:00.000Z']);
  });
});

describe('tailRecurrenceFor: deleted occurrences follow the edit (152, 188, 189)', () => {
  /** A weekly series on UTC, Mondays 08:00 from 03.08: its clock is the same
   *  on every test machine. */
  const mondays = {
    ...weekly,
    recurrence: { ...weekly.recurrence, rrule: 'FREQ=WEEKLY' },
  };
  const deleting = (series: typeof mondays, exceptions: string[]) => ({
    ...series,
    recurrence: { ...series.recurrence, exceptions },
  });
  /** Local midnight of a day of August 2026, as an all-day series spells it. */
  const midnight = (day: number) => new Date(2026, 7, day).toISOString();

  it('moves a deleted occurrence by its place when the date moves (152)', () => {
    // Cut at the 2nd Monday, the 4th deleted; "this and all following" moved
    // to Tuesday: the deleted 3rd one from the cut is a deleted 3rd Tuesday.
    const master = deleting(mondays, ['2026-08-24T08:00:00.000Z']);
    const plan = planSeriesSplit(master, '2026-08-10T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master,
      cutoffIso: '2026-08-10T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-11T08:00:00.000Z', all_day: false },
    });
    expect(tail?.exceptions).toEqual(['2026-08-25T08:00:00.000Z']);
    expect(tail?.rrule).toBe('FREQ=WEEKLY');
  });

  it('keeps an evening deletion on its day when the series becomes all-day', () => {
    // Daily 18:00 UTC, the 27th deleted; the new series is all-day from the
    // 24th. Left at 18:00 the exception sat closer to the 28th's midnight and
    // deleted that day instead.
    const daily = {
      ...weekly,
      start: '2026-08-20T18:00:00.000Z',
      end: '2026-08-20T19:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY', exceptions: ['2026-08-27T18:00:00.000Z'] },
      tzid: null,
    };
    const plan = planSeriesSplit(daily, '2026-08-24T18:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: daily,
      cutoffIso: '2026-08-24T18:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: midnight(24), all_day: true },
    });
    expect(tail?.exceptions).toEqual([midnight(27)]);
    expect(tail?.tzid).toBeNull();
  });

  it('gives a deleted all-day occurrence the new time of day, and the device zone', () => {
    const allDay = {
      ...weekly,
      start: midnight(20),
      end: midnight(21),
      all_day: true,
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [midnight(27)] },
      tzid: null,
    };
    const plan = planSeriesSplit(allDay, midnight(24), []);
    const nineOn = (day: number) => new Date(2026, 7, day, 9).toISOString();
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: allDay,
      cutoffIso: midnight(24),
      plan: cutOf(plan),
      tail: { start: nineOn(24), all_day: false },
    });
    expect(tail?.exceptions).toEqual([nineOn(27)]);
    // "Ganztägig aus": the series gets the zone a created one does, the core's
    // default for this device (E1). This pins that the tail asks for it; its
    // spelling (117a, 22a) is pinned by the literal tests below and the core's.
    expect(tail?.tzid ?? null).toBe(deviceDefaultZone(null, deviceZoneFacts(deviceZoneName(), [])).zone);
  });

  it('drops a deletion on a day a new rule never meets (188)', () => {
    const master = deleting(mondays, ['2026-08-24T08:00:00.000Z']);
    const plan = planSeriesSplit(master, '2026-08-10T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master,
      cutoffIso: '2026-08-10T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-11T08:00:00.000Z', all_day: false },
      rule: { form: 'FREQ=WEEKLY;BYDAY=TU,FR', opened: 'FREQ=WEEKLY' },
    });
    expect(tail?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU,FR');
    expect(tail?.exceptions).toEqual([]);
  });

  it('carries a deletion by its place when the rule set is the moved one (196)', () => {
    // Weekly from Monday, "every Tuesday" set with the date on Tuesday: the
    // same series as weekly from Tuesday, so the same deletions.
    const master = deleting(mondays, ['2026-08-24T08:00:00.000Z']);
    const plan = planSeriesSplit(master, '2026-08-10T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master,
      cutoffIso: '2026-08-10T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-11T08:00:00.000Z', all_day: false },
      rule: { form: 'FREQ=WEEKLY;BYDAY=TU', opened: 'FREQ=WEEKLY' },
    });
    expect(tail?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
    expect(tail?.exceptions).toEqual(['2026-08-25T08:00:00.000Z']);
  });

  it('keeps a deletion on a day the new rule still meets (188)', () => {
    // Every second week: the 17th is no occurrence any more, the 24th is.
    const master = deleting(mondays, ['2026-08-17T08:00:00.000Z', '2026-08-24T08:00:00.000Z']);
    const plan = planSeriesSplit(master, '2026-08-10T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master,
      cutoffIso: '2026-08-10T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-10T08:00:00.000Z', all_day: false },
      rule: { form: 'FREQ=WEEKLY;INTERVAL=2', opened: 'FREQ=WEEKLY' },
    });
    expect(tail?.exceptions).toEqual(['2026-08-24T08:00:00.000Z']);
  });

  it('leaves the deletions of "every Monday" moved to a Tuesday on Monday (189)', () => {
    const named = {
      ...mondays,
      recurrence: {
        ...mondays.recurrence,
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: ['2026-08-24T08:00:00.000Z'],
      },
    };
    const plan = planSeriesSplit(named, '2026-08-10T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: named,
      cutoffIso: '2026-08-10T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-11T08:00:00.000Z', all_day: false },
    });
    expect(tail?.exceptions).toEqual(['2026-08-24T08:00:00.000Z']);
  });

  it('reaches a deletion years ahead', () => {
    const daily = {
      ...weekly,
      start: '2026-01-01T08:00:00.000Z',
      end: '2026-01-01T09:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY', exceptions: ['2029-01-10T08:00:00.000Z'] },
      tzid: null,
    };
    const plan = planSeriesSplit(daily, '2026-01-10T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: daily,
      cutoffIso: '2026-01-10T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-01-11T08:00:00.000Z', all_day: false },
    });
    expect(tail?.exceptions).toEqual(['2029-01-11T08:00:00.000Z']);
  });

  it('keeps an exception a row stands in for as spelled when the series is rewritten whole', () => {
    // Nothing before the cut: the series is rewritten in place. The 2nd
    // occurrence is deleted, the 3rd was changed in Outlook and has its row.
    const master = deleting(mondays, ['2026-08-10T08:00:00Z', '2026-08-17T08:00:00Z']);
    const changed: RecurringRow = {
      id: 'ev-1::rid::2026-08-17T08:00:00Z',
      start: '2026-08-17T10:00:00.000Z',
      end: '2026-08-17T11:00:00.000Z',
      all_day: false,
      recurrence: null,
    };
    const plan = wholeOf(planSeriesSplit(master, master.start, [changed]));
    expect(plan.deleted).toEqual(['2026-08-10T08:00:00Z']);
    expect(plan.standing).toEqual(['2026-08-17T08:00:00Z']);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master,
      cutoffIso: master.start,
      plan,
      tail: { start: '2026-08-04T08:00:00.000Z', all_day: false },
    });
    expect(tail?.exceptions).toEqual(['2026-08-11T08:00:00.000Z', '2026-08-17T08:00:00Z']);
  });

  it('writes no series when the repeat field was cleared', () => {
    const plan = planSeriesSplit(mondays, '2026-08-10T08:00:00.000Z', []);
    expect(
      tailRecurrenceFor({
        endsByDate: false,
        master: mondays,
        cutoffIso: '2026-08-10T08:00:00.000Z',
        plan: cutOf(plan),
        tail: { start: '2026-08-10T08:00:00.000Z', all_day: false },
        rule: { form: null, opened: 'FREQ=WEEKLY' },
      }),
    ).toBeNull();
  });

  it('counts a changed rule against what the field was filled with', () => {
    // The desktop fills the field from the opened row: a row the provider
    // keeps for one occurrence may carry no rule. Untouched, it is no change,
    // and the new series keeps the series' rule.
    const plan = planSeriesSplit(mondays, '2026-08-10T08:00:00.000Z', []);
    expect(
      tailRecurrenceFor({
        endsByDate: false,
        master: mondays,
        cutoffIso: '2026-08-10T08:00:00.000Z',
        plan: cutOf(plan),
        tail: { start: '2026-08-10T08:00:00.000Z', all_day: false },
        rule: { form: null, opened: null },
      })?.rrule,
    ).toBe('FREQ=WEEKLY');
  });

  it('keeps the deletions of "every weekday" moved onto another of its days', () => {
    // Monday moved to Tuesday: Wednesday and Thursday stay where they were,
    // so the deleted Thursday stays deleted, and Friday stays.
    const weekdays = {
      ...mondays,
      recurrence: {
        ...mondays.recurrence,
        rrule: 'FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR',
        exceptions: ['2026-08-27T08:00:00.000Z'],
      },
    };
    const plan = planSeriesSplit(weekdays, '2026-08-24T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: weekdays,
      cutoffIso: '2026-08-24T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-25T08:00:00.000Z', all_day: false },
    });
    expect(tail?.exceptions).toEqual(['2026-08-27T08:00:00.000Z']);
  });

  it('still moves a deletion with the date when only the end changed', () => {
    // A new COUNT is no new rule: the occurrences are the same (188).
    const counted = deleting(
      { ...mondays, recurrence: { ...mondays.recurrence, rrule: 'FREQ=WEEKLY;COUNT=10' } },
      ['2026-08-24T08:00:00.000Z'],
    );
    const plan = planSeriesSplit(counted, '2026-08-10T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: counted,
      cutoffIso: '2026-08-10T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-11T08:00:00.000Z', all_day: false },
      rule: { form: 'FREQ=WEEKLY;COUNT=12', opened: 'FREQ=WEEKLY;COUNT=10' },
    });
    expect(tail?.exceptions).toEqual(['2026-08-25T08:00:00.000Z']);
  });

  describe('the zone of the series written from the cut', () => {
    /** The device in Berlin, whatever zone the test machine is in. */
    const inBerlin = <T,>(body: () => T): T => {
      const real = new Intl.DateTimeFormat().resolvedOptions();
      const spy = vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
        ...real,
        timeZone: 'Europe/Berlin',
      });
      try {
        return body();
      } finally {
        spy.mockRestore();
      }
    };
    const inNewYork = {
      ...mondays,
      recurrence: { ...mondays.recurrence },
      tzid: 'America/New_York',
    };

    it('keeps the zone while the series stays timed', () => {
      const plan = planSeriesSplit(inNewYork, '2026-08-10T08:00:00.000Z', []);
      const tail = inBerlin(() =>
        tailRecurrenceFor({
          endsByDate: false,
          master: inNewYork,
          cutoffIso: '2026-08-10T08:00:00.000Z',
          plan: cutOf(plan),
          tail: { start: '2026-08-10T09:00:00.000Z', all_day: false },
        }),
      );
      expect(tail?.tzid).toBe('America/New_York');
    });

    it('drops the zone when the series becomes all-day', () => {
      const plan = planSeriesSplit(inNewYork, '2026-08-10T08:00:00.000Z', []);
      const tail = inBerlin(() =>
        tailRecurrenceFor({
          endsByDate: false,
          master: inNewYork,
          cutoffIso: '2026-08-10T08:00:00.000Z',
          plan: cutOf(plan),
          tail: { start: '2026-08-09T22:00:00.000Z', all_day: true },
        }),
      );
      expect(tail?.tzid).toBeNull();
    });

    it("reads a deletion's day on the device's calendar when the clocks differ", () => {
      // Daily 19:00 New York is 01:00 the next day in Berlin. Switched to
      // all-day under a new rule, the deleted Monday evening is the Tuesday
      // the user saw it on, not the Monday of New York.
      const newYorkEvenings = {
        ...mondays,
        start: '2026-08-24T23:00:00.000Z',
        end: '2026-08-25T00:00:00.000Z',
        recurrence: {
          rrule: 'FREQ=DAILY',
          exceptions: ['2026-09-07T23:00:00.000Z'],
        },
        tzid: 'America/New_York',
      };
      const tail = inBerlin(() => {
        const plan = planSeriesSplit(newYorkEvenings, '2026-08-31T23:00:00.000Z', []);
        return tailRecurrenceFor({
          endsByDate: false,
          master: newYorkEvenings,
          cutoffIso: '2026-08-31T23:00:00.000Z',
          plan: cutOf(plan),
          tail: { start: '2026-08-31T22:00:00.000Z', all_day: true },
          rule: { form: 'FREQ=WEEKLY;BYDAY=TU', opened: 'FREQ=DAILY' },
        });
      });
      expect(tail?.exceptions).toEqual(['2026-09-07T22:00:00.000Z']);
    });

    it("gives an all-day series that gets a time of day the device's zone", () => {
      const allDay = {
        ...mondays,
        start: '2026-08-02T22:00:00.000Z',
        end: '2026-08-03T22:00:00.000Z',
        all_day: true,
      };
      const tail = inBerlin(() => {
        const plan = planSeriesSplit(allDay, '2026-08-09T22:00:00.000Z', []);
        return tailRecurrenceFor({
          endsByDate: false,
          master: allDay,
          cutoffIso: '2026-08-09T22:00:00.000Z',
          plan: cutOf(plan),
          tail: { start: '2026-08-10T07:00:00.000Z', all_day: false },
        });
      });
      expect(tail?.tzid).toBe('Europe/Berlin');
    });

    it('writes that zone as a created series gets it: canonically (117a), UTC where the calendar cannot store it (22a)', () => {
      const allDay = {
        ...mondays,
        start: '2026-08-02T22:00:00.000Z',
        end: '2026-08-03T22:00:00.000Z',
        all_day: true,
      };
      const onDevice = <T,>(zone: string, body: () => T): T => {
        const real = new Intl.DateTimeFormat().resolvedOptions();
        const spy = vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
          ...real,
          timeZone: zone,
        });
        try {
          return body();
        } finally {
          spy.mockRestore();
        }
      };
      const tailIn = (time_zones?: 'all' | 'none' | string[]) =>
        onDevice('Asia/Calcutta', () => {
          const plan = planSeriesSplit(allDay, '2026-08-09T22:00:00.000Z', []);
          return tailRecurrenceFor({
            endsByDate: false,
            master: allDay,
            cutoffIso: '2026-08-09T22:00:00.000Z',
            plan: cutOf(plan),
            tail: { start: '2026-08-10T07:00:00.000Z', all_day: false },
            calendar:
              time_zones === undefined
                ? undefined
                : { time_zones, end_zone: true, occurrence_zone: true, clears_zone: true },
          });
        });
      expect(tailIn()?.tzid).toBe('Asia/Kolkata');
      expect(tailIn(['Asia/Kolkata'])?.tzid).toBe('Asia/Kolkata');
      expect(tailIn(['Europe/Berlin'])?.tzid ?? null).toBeNull();
    });

    it('a tail turning timed takes the core’s device default', () => {
      const allDay = {
        ...mondays,
        start: '2026-08-02T22:00:00.000Z',
        end: '2026-08-03T22:00:00.000Z',
        all_day: true,
      };
      const asked: { op: string; calendar?: unknown }[] = [];
      installEventZoneFormRules({
        eventZoneFormJson: (question) => {
          asked.push(JSON.parse(question) as { op: string; calendar?: unknown });
          return eventZoneFormJson(question);
        },
      });
      try {
        const calendar = { time_zones: 'none' as const, end_zone: true, occurrence_zone: true, clears_zone: true };
        const plan = planSeriesSplit(allDay, '2026-08-09T22:00:00.000Z', []);
        const tail = tailRecurrenceFor({
          endsByDate: false,
          master: allDay,
          cutoffIso: '2026-08-09T22:00:00.000Z',
          plan: cutOf(plan),
          tail: { start: '2026-08-10T07:00:00.000Z', all_day: false },
          calendar,
        });
        expect(asked.filter((question) => question.op === 'deviceDefault')).toEqual([
          expect.objectContaining({ op: 'deviceDefault', calendar }),
        ]);
        // A calendar that stores no zones: the core gives none.
        expect(tail?.tzid ?? null).toBeNull();
      } finally {
        installEventZoneFormRules({ eventZoneFormJson });
      }
    });
  });
});

describe('tailRecurrenceFor: the rule moves with a new date (189, 192-194)', () => {
  /** "Every Monday" at 08:00 on UTC from 03.08, the 24th deleted. */
  const named = {
    ...weekly,
    recurrence: {
      rrule: 'FREQ=WEEKLY;BYDAY=MO',
      exceptions: ['2026-08-24T08:00:00.000Z'],
    },
    tzid: null as string | null,
  };

  it('moves "every Monday" to Tuesday, and its deletions by their place', () => {
    const plan = planSeriesSplit(named, '2026-08-10T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: named,
      cutoffIso: '2026-08-10T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-11T08:00:00.000Z', all_day: false },
      opened: '2026-08-10T08:00:00.000Z',
    });
    expect(tail?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
    expect(tail?.exceptions).toEqual(['2026-08-25T08:00:00.000Z']);
  });

  it('moves the end with the start, so the last occurrence stays (194)', () => {
    const until = {
      ...weekly,
      recurrence: {
        rrule: 'FREQ=DAILY;UNTIL=20260831T080000Z',
        exceptions: [] as string[],
      },
      tzid: null as string | null,
    };
    const plan = planSeriesSplit(until, '2026-08-24T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: until,
      cutoffIso: '2026-08-24T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-25T08:00:00.000Z', all_day: false },
      opened: '2026-08-24T08:00:00.000Z',
    });
    expect(tail?.rrule).toBe('FREQ=DAILY;UNTIL=20260901T080000Z');
  });

  it('refuses a rule that cannot move by whole days, before anything is written (193)', () => {
    const second = {
      ...weekly,
      start: '2026-08-11T08:00:00.000Z',
      end: '2026-08-11T09:00:00.000Z',
      recurrence: {
        rrule: 'FREQ=MONTHLY;BYDAY=2TU',
        exceptions: [] as string[],
      },
      tzid: null as string | null,
    };
    const plan = planSeriesSplit(second, '2026-09-08T08:00:00.000Z', []);
    let thrown: unknown;
    try {
      tailRecurrenceFor({
        endsByDate: false,
        master: second,
        cutoffIso: '2026-09-08T08:00:00.000Z',
        plan: cutOf(plan),
        tail: { start: '2026-09-09T08:00:00.000Z', all_day: false },
        opened: '2026-09-08T08:00:00.000Z',
      });
    } catch (err) {
      thrown = err;
    }
    expect(thrown).toBeInstanceOf(TailShiftRefusedError);
    expect((thrown as TailShiftRefusedError).reason).toBe('ordinal_weekday');
  });

  it('writes a rule the user set as it is, whatever the date did', () => {
    const plan = planSeriesSplit(named, '2026-08-10T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: named,
      cutoffIso: '2026-08-10T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-11T08:00:00.000Z', all_day: false },
      opened: '2026-08-10T08:00:00.000Z',
      // Set back to Monday by hand, with the date on Tuesday.
      rule: { form: 'FREQ=WEEKLY;BYDAY=MO', opened: 'FREQ=WEEKLY;BYDAY=MO', touched: true },
    });
    expect(tail?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO');
  });

  it('moves nothing without the start the edit is read against', () => {
    const plan = planSeriesSplit(named, '2026-08-10T08:00:00.000Z', []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: named,
      cutoffIso: '2026-08-10T08:00:00.000Z',
      plan: cutOf(plan),
      tail: { start: '2026-08-11T08:00:00.000Z', all_day: false },
    });
    expect(tail?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO');
  });
});

describe('tailRecurrenceFor: a whole series moved from its own start (198)', () => {
  it('moves the deletions of a series that starts off its rule by their place', () => {
    // "Every Monday" from a Wednesday, the whole series a day on: its start
    // stays off the rule, and the deleted 24 August is the deleted 25th.
    const offRule = {
      ...weekly,
      start: '2026-08-05T08:00:00.000Z',
      end: '2026-08-05T09:00:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: ['2026-08-24T08:00:00.000Z'],
      },
      tzid: null as string | null,
    };
    const plan = planSeriesSplit(offRule, offRule.start, []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: offRule,
      cutoffIso: offRule.start,
      plan: wholeOf(plan),
      tail: { start: '2026-08-06T08:00:00.000Z', all_day: false },
      opened: offRule.start,
      whole: true,
    });
    expect(tail?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
    expect(tail?.exceptions).toEqual(['2026-08-25T08:00:00.000Z']);
  });

  it('keeps its deleted first occurrence deleted', () => {
    // Every Monday from 3 August, that first Monday deleted, the whole series
    // an hour later: nobody is saving the first occurrence.
    const first = {
      ...weekly,
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: ['2026-08-03T08:00:00.000Z'],
      },
      tzid: null as string | null,
    };
    const plan = planSeriesSplit(first, first.start, []);
    const tail = tailRecurrenceFor({
      endsByDate: false,
      master: first,
      cutoffIso: first.start,
      plan: wholeOf(plan),
      tail: { start: '2026-08-03T09:00:00.000Z', all_day: false },
      opened: first.start,
      whole: true,
    });
    expect(tail?.exceptions).toEqual(['2026-08-03T09:00:00.000Z']);
  });
});

describe("tailSeriesFor: the master's own end zone (3a)", () => {
  /** A weekly flight that leaves Berlin and lands in New York. */
  const flight = {
    ...weekly,
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] as string[] },
    tzid: 'Europe/Berlin' as string | null,
    end_tzid: 'America/New_York' as string | null,
  };
  const cut = '2026-08-17T08:00:00.000Z';

  it('keeps the end zone while the tail stays timed (E7)', () => {
    const series = tailSeriesFor({
      endsByDate: false,
      master: flight,
      cutoffIso: cut,
      plan: planSeriesSplit(flight, cut, [])!,
      tail: { start: cut, all_day: false },
    });
    expect(series.tzid).toBe('Europe/Berlin');
    expect(series.end_tzid).toBe('America/New_York');
  });

  it('gives both edges none where the tail becomes all-day', () => {
    const series = tailSeriesFor({
      endsByDate: false,
      master: flight,
      cutoffIso: cut,
      plan: planSeriesSplit(flight, cut, [])!,
      tail: { start: '2026-08-16T22:00:00.000Z', all_day: true },
    });
    expect(series.tzid).toBeNull();
    expect(series.end_tzid).toBeNull();
  });

  it('keeps both zones where the repeat is cleared (F2)', () => {
    const series = tailSeriesFor({
      endsByDate: false,
      master: flight,
      cutoffIso: cut,
      plan: planSeriesSplit(flight, cut, [])!,
      tail: { start: cut, all_day: false },
      rule: { form: null, opened: 'FREQ=WEEKLY;BYDAY=MO' },
    });
    expect(series).toEqual({
      recurrence: null,
      tzid: 'Europe/Berlin',
      end_tzid: 'America/New_York',
    });
  });
});

describe('movedTailRule (189, 192-194)', () => {
  /** An instant of 2026 on UTC, the clock of a series without a zone. */
  const at = (day: string, time = '09:00') => `2026-${day}T${time}:00.000Z`;
  const utc = { tzid: null, all_day: false, endsByDate: false };
  const moved = (
    rrule: string,
    from: string,
    opened: string,
    start: string,
    series: TailRuleMove['series'] = utc,
  ) => movedTailRule({ rrule, series, from, opened, tail: { start, all_day: series.all_day } });
  const shifted = (rrule: string) => ({ outcome: 'shifted', rrule });

  it('moves the days a rule names with a new date', () => {
    expect(moved('FREQ=WEEKLY;BYDAY=MO', at('08-24'), at('08-24'), at('08-25'))).toEqual(
      shifted('FREQ=WEEKLY;BYDAY=TU'),
    );
    expect(
      moved('FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR', at('08-24'), at('08-24'), at('08-25')),
    ).toEqual(shifted('FREQ=WEEKLY;BYDAY=TU,WE,TH,FR,SA'));
    expect(
      moved('FREQ=MONTHLY;BYMONTHDAY=10;COUNT=4', at('09-10'), at('09-10'), at('09-11')),
    ).toEqual(shifted('FREQ=MONTHLY;BYMONTHDAY=11;COUNT=4'));
  });

  it('refuses a rule whose meaning a move by days would change (193)', () => {
    expect(moved('FREQ=MONTHLY;BYMONTHDAY=10', at('09-10'), at('09-10'), at('09-30'))).toEqual({
      outcome: 'refused',
      reason: 'month_end',
    });
    expect(moved('FREQ=MONTHLY;BYDAY=2TU', at('09-08'), at('09-08'), at('09-09'))).toEqual({
      outcome: 'refused',
      reason: 'ordinal_weekday',
    });
  });

  it('takes the days of a rule that follows its start from the new start', () => {
    // Monthly from the 25th moved to the 2nd of the next month: a drag refuses
    // it, the new start says which day it is.
    expect(moved('FREQ=MONTHLY;COUNT=5', at('08-25'), at('08-25'), at('09-02'))).toEqual(
      shifted('FREQ=MONTHLY;COUNT=5'),
    );
  });

  it('moves the end as far as the first occurrence moved (194)', () => {
    expect(
      moved('FREQ=DAILY;UNTIL=20260831T090000Z', at('08-24'), at('08-24'), at('08-25')),
    ).toEqual(shifted('FREQ=DAILY;UNTIL=20260901T090000Z'));
    // A later time on the same day: the last occurrence still falls within it.
    expect(
      moved('FREQ=DAILY;UNTIL=20260831T090000Z', at('08-24'), at('08-24'), at('08-24', '11:00')),
    ).toEqual(shifted('FREQ=DAILY;UNTIL=20260831T110000Z'));
    // An all-day series' date bound, by days.
    const midnight = (day: number) => new Date(2026, 7, day).toISOString();
    expect(
      moved('FREQ=DAILY;UNTIL=20260831', midnight(24), midnight(24), midnight(25), {
        tzid: null,
        all_day: true,
        endsByDate: false,
      }),
    ).toEqual(shifted('FREQ=DAILY;UNTIL=20260901'));
  });

  it('ends a monthly series that begins anew on another day on its last place (194)', () => {
    // All-day on the 25th until 25 October, moved to the 2nd: each occurrence
    // moves by another number of days. Moved by the first one's seven, the
    // bound cut off 2 November, the place of 25 October.
    const midnight = (month: number, day: number) => new Date(2026, month - 1, day).toISOString();
    expect(
      moved('FREQ=MONTHLY;UNTIL=20261025', midnight(9, 25), midnight(9, 25), midnight(10, 2), {
        tzid: null,
        all_day: true,
        endsByDate: false,
      }),
    ).toEqual(shifted('FREQ=MONTHLY;UNTIL=20261102'));
  });

  it('ends a series that gets a time of day on its last occurrence, not at its midnight (194)', () => {
    // All-day until 31 August; from the 26th on at 18:00, a day later. The
    // date bound read at midnight dropped the last one, 1 September 18:00.
    const midnight = (day: number) => new Date(2026, 7, day).toISOString();
    const evening = (month: number, day: number) => new Date(2026, month - 1, day, 18);
    const utc = (when: Date) => when.toISOString().replace(/[-:]/g, '').replace(/\.\d{3}/, '');
    expect(
      movedTailRule({
        rrule: 'FREQ=DAILY;UNTIL=20260831',
        series: { tzid: null, all_day: true, endsByDate: false },
        from: midnight(26),
        opened: midnight(26),
        tail: { start: evening(8, 27).toISOString(), all_day: false },
      }),
    ).toEqual(shifted(`FREQ=DAILY;UNTIL=${utc(evening(9, 1))}`));
  });

  it('ends a series cut at its last occurrence, which gets a time of day, on it (194)', () => {
    // All-day until 31 August, cut there and given 18:00: read at its
    // midnight, the date bound left the new series without an occurrence.
    const at31 = new Date(2026, 7, 31, 18);
    expect(
      movedTailRule({
        rrule: 'FREQ=DAILY;UNTIL=20260831',
        series: { tzid: null, all_day: true, endsByDate: false },
        from: new Date(2026, 7, 31).toISOString(),
        opened: new Date(2026, 7, 31).toISOString(),
        tail: { start: at31.toISOString(), all_day: false },
      }),
    ).toEqual(
      shifted(`FREQ=DAILY;UNTIL=${at31.toISOString().replace(/[-:]/g, '').replace(/\.\d{3}/, '')}`),
    );
  });

  it('gives a very long all-day series that gets a time of day its last day at that time', () => {
    // Past the count, the date bound is not read at its midnight either.
    const evening = (year: number, month: number, day: number) => new Date(year, month - 1, day, 18);
    const utcOf = (when: Date) => when.toISOString().replace(/[-:]/g, '').replace(/\.\d{3}/, '');
    expect(
      movedTailRule({
        rrule: 'FREQ=DAILY;UNTIL=20401231',
        series: { tzid: null, all_day: true, endsByDate: false },
        from: new Date(2026, 9, 5).toISOString(),
        opened: new Date(2026, 9, 5).toISOString(),
        tail: { start: evening(2026, 10, 5).toISOString(), all_day: false },
      }),
    ).toEqual(shifted(`FREQ=DAILY;UNTIL=${utcOf(evening(2040, 12, 31))}`));
  });

  it('writes a date bound as a time once the series gets a time of day, on a day without an occurrence too', () => {
    // Mondays until Wednesday 30 December: that bound day holds no occurrence,
    // and the series keeps its length either way; a timed series takes the
    // bound as a time, as RFC 5545 has it.
    const at = (day: number, hour = 0) => new Date(2026, 9, day, hour);
    const utcOf = (when: Date) => when.toISOString().replace(/[-:]/g, '').replace(/\.\d{3}/, '');
    expect(
      movedTailRule({
        rrule: 'FREQ=WEEKLY;BYDAY=MO;UNTIL=20261230',
        series: { tzid: null, all_day: true, endsByDate: false },
        from: at(5).toISOString(),
        opened: at(5).toISOString(),
        tail: { start: at(5, 9).toISOString(), all_day: false },
      }),
    ).toEqual(shifted(`FREQ=WEEKLY;BYDAY=MO;UNTIL=${utcOf(new Date(2026, 11, 30, 9))}`));
  });

  it('moves the end of a very long series by the days, without counting it', () => {
    expect(
      moved('FREQ=DAILY;UNTIL=20991231T235959Z', at('08-24'), at('08-24'), at('08-25')),
    ).toEqual(shifted('FREQ=DAILY;UNTIL=21000101T235959Z'));
  });

  it('keeps the end of a day the repeat field writes when only the time moves', () => {
    // Still 31 December, the day the field shows; moved by the hour it would
    // read 1 January, and touching the field then added that day.
    expect(
      moved('FREQ=DAILY;UNTIL=20261231T235959Z', at('10-05'), at('10-05'), at('10-05', '10:00')),
    ).toEqual(shifted('FREQ=DAILY;UNTIL=20261231T235959Z'));
  });

  it('moves the days only when this edit moved the date (192)', () => {
    // Opened on the Wednesday its occurrence was moved to on its own, and
    // saved with a new title only: Mondays stay Mondays, and the end follows
    // the occurrence's own time, so the last one is not cut off.
    expect(
      moved('FREQ=WEEKLY;BYDAY=MO', at('08-24'), at('08-26', '10:00'), at('08-26', '10:00')),
    ).toEqual(shifted('FREQ=WEEKLY;BYDAY=MO'));
    expect(
      moved(
        'FREQ=WEEKLY;BYDAY=MO;UNTIL=20260907T090000Z',
        at('08-24'),
        at('08-26', '10:00'),
        at('08-26', '10:00'),
      ),
    ).toEqual(shifted('FREQ=WEEKLY;BYDAY=MO;UNTIL=20260907T100000Z'));
    // Put on Thursday in this edit: counted from its place, the rule names
    // the new start.
    expect(
      moved('FREQ=WEEKLY;BYDAY=MO', at('08-24'), at('08-26', '10:00'), at('08-27', '10:00')),
    ).toEqual(shifted('FREQ=WEEKLY;BYDAY=TH'));
  });

  it('refuses a rule that names its times only when this edit changes the time', () => {
    expect(moved('FREQ=DAILY;BYHOUR=9', at('08-24'), at('08-24'), at('08-24', '11:00'))).toEqual(
      { outcome: 'refused', reason: 'time_of_day' },
    );
    expect(
      moved('FREQ=DAILY;BYHOUR=9', at('08-24'), at('08-24', '10:00'), at('08-24', '10:00')),
    ).toEqual(shifted('FREQ=DAILY;BYHOUR=9'));
  });

  it("reads the day on the series' own clock", () => {
    // Monday 20:00 in New York is 00:00 UTC on Tuesday. Moved to 02:00 New
    // York the next morning, the series' day is Tuesday; moved to 23:00 the
    // same evening, it is still Monday.
    const newYork = { tzid: 'America/New_York', all_day: false, endsByDate: false };
    const mondayEvening = '2026-08-25T00:00:00.000Z';
    expect(
      moved('FREQ=WEEKLY;BYDAY=MO', mondayEvening, mondayEvening, '2026-08-25T06:00:00.000Z', newYork),
    ).toEqual(shifted('FREQ=WEEKLY;BYDAY=TU'));
    expect(
      moved('FREQ=WEEKLY;BYDAY=MO', mondayEvening, mondayEvening, '2026-08-25T03:00:00.000Z', newYork),
    ).toEqual(shifted('FREQ=WEEKLY;BYDAY=MO'));
  });

  it("counts the device's days when the series becomes all-day on its day", () => {
    // Local midnight of the Monday may be Sunday on UTC; the date did not move.
    const monday = new Date(2026, 7, 24, 9).toISOString();
    expect(
      movedTailRule({
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        series: utc,
        from: monday,
        opened: monday,
        tail: { start: new Date(2026, 7, 24).toISOString(), all_day: true },
      }),
    ).toEqual(shifted('FREQ=WEEKLY;BYDAY=MO'));
  });

  it('gives back the rule as written when nothing moved', () => {
    expect(moved('RRULE:FREQ=WEEKLY;BYDAY=MO;', at('08-24'), at('08-24'), at('08-24'))).toEqual(
      shifted('RRULE:FREQ=WEEKLY;BYDAY=MO;'),
    );
  });
});

describe('the slot rule, asked once per series', () => {
  it('asks the core for a series clock a handful of times, not once per comparison', () => {
    // Which clock a series is read on crosses the WASM or FFI boundary. A
    // year of a daily series against sixty rows of its own asked it for every
    // comparison — tens of thousands of calls on the phone.
    let asked = 0;
    installSeriesClockRules({
      seriesClockZone: seriesClockZoneThroughCore,
      canonicalZone: canonicalZoneThroughCore,
      expansionClock: (allDay, tzid) => {
        asked += 1;
        return expansionClockThroughCore(allDay, tzid);
      },
      seriesClockChangeJson,
      movedSlotsJson,
    });
    try {
      const daily = {
        ...weekly,
        recurrence: { ...weekly.recurrence, rrule: 'FREQ=DAILY' },
      };
      const rows = Array.from({ length: 60 }, (_, i) =>
        rowOf(new Date(Date.parse(weekly.start) + i * 7 * 86_400_000).toISOString()),
      );
      const range = { start: new Date('2026-08-01T00:00:00Z'), end: new Date('2027-08-01T00:00:00Z') };
      asked = 0;
      expandAll([daily, ...rows], range);
      expect(asked).toBeLessThan(10);
      // The split's reading compares every exception with every row, and
      // every cancelled row with every slot found so far.
      const excepted = {
        ...daily,
        recurrence: {
          ...daily.recurrence,
          exceptions: rows.map((row) => row.id.split('::rid::')[1]),
        },
      };
      const cancelled = rows.map((_row, i) =>
        rowOf(new Date(Date.parse(weekly.start) + (i * 7 + 3) * 86_400_000).toISOString(), undefined, {
          cancelled: true,
        }),
      );
      asked = 0;
      expect(deletedSlots(excepted, [...rows, ...cancelled])).toHaveLength(60);
      expect(asked).toBeLessThan(10);
    } finally {
      installSeriesClockRules({
        seriesClockZone: seriesClockZoneThroughCore,
        canonicalZone: canonicalZoneThroughCore,
        expansionClock: expansionClockThroughCore,
        seriesClockChangeJson,
        movedSlotsJson,
      });
    }
  });
});

// Stage 12, part 3 (DESIGN-series-time-zone.md, 140a, D1, D4): a legacy end
// `…T235959Z` at New York's blind spot (19:00 in winter, 00:00 UTC) reads as a
// cut only through the 105a guard. It is settled on its own calendar before it
// is moved or carried: through its own date where the calendar stores the end
// as a date, else as the 106a cut that keeps 105a's reading.
describe('a legacy end at the blind spot is settled on its calendar first', () => {
  const NY = 'America/New_York';
  const legacy = 'FREQ=DAILY;UNTIL=20261110T235959Z';
  const at1800 = (start: string) => ({ start, allDay: false, tzid: NY });
  const move = (rrule: string, endsByDate: boolean, from: string, start: string) =>
    movedTailRule({
      rrule,
      series: { tzid: NY, all_day: false, endsByDate },
      from,
      opened: from,
      tail: { start, all_day: false },
    });
  const ruleOf = (moved: ReturnType<typeof movedTailRule>) => {
    expect(moved.outcome).toBe('shifted');
    return moved.outcome === 'shifted' ? moved.rrule : '';
  };

  it('movedTailRule of a legacy end at 19:00 New York keeps the real last day on an ends-by-date calendar', () => {
    const rrule = ruleOf(move(legacy, true, '2026-11-03T00:00:00Z', '2026-11-02T23:00:00Z'));
    expect(rrule).toBe('FREQ=DAILY;UNTIL=20261111T045959Z');
    const end = seriesEndOf(rrule, at1800('2026-11-02T23:00:00Z'), null);
    expect(end?.endDay).toBe('2026-11-10');
    expect(end?.endDay).not.toBe('2026-11-09');
  });

  it('keeps that day for "this and all following" moved to 18:00', () => {
    const rrule = ruleOf(move(legacy, true, '2026-11-06T00:00:00Z', '2026-11-05T23:00:00Z'));
    expect(seriesEndOf(rrule, at1800('2026-11-05T23:00:00Z'), null)?.endDay).toBe('2026-11-10');
  });

  it('keeps the cut 105a reads on any other calendar, and gains no day', () => {
    const rrule = ruleOf(move(legacy, false, '2026-11-03T00:00:00Z', '2026-11-02T23:00:00Z'));
    expect(rrule).toBe('FREQ=DAILY;UNTIL=20261110T225958Z');
    expect(seriesEndOf(rrule, at1800('2026-11-02T23:00:00Z'), null)?.endDay).toBe('2026-11-09');
  });

  it('moves a canonical end with its day', () => {
    const rrule = ruleOf(move('FREQ=DAILY;UNTIL=20261111T045959Z', false, '2026-11-03T00:00:00Z', '2026-11-02T23:00:00Z'));
    expect(seriesEndOf(rrule, at1800('2026-11-02T23:00:00Z'), null)?.endDay).toBe('2026-11-10');
  });

  it('gives the legacy text back where nothing moved', () => {
    expect(ruleOf(move(legacy, true, '2026-11-03T00:00:00Z', '2026-11-03T00:00:00Z'))).toBe(legacy);
  });

  const legacyRow = {
    id: 'ny-1900',
    start: '2026-11-03T00:00:00.000Z',
    end: '2026-11-03T01:00:00.000Z',
    all_day: false,
    recurrence: { rrule: legacy, exceptions: ['2026-11-05T00:00:00Z'] },
    tzid: NY as string | null,
  };

  it("settles the split remainder on the master's calendar", () => {
    const cutoffIso = '2026-11-07T00:00:00.000Z';
    const plan = cutOf(planSeriesSplit(legacyRow, cutoffIso, []));
    const tail = (endsByDate: boolean) =>
      tailRecurrenceFor({
        endsByDate,
        master: legacyRow,
        cutoffIso,
        plan,
        tail: { start: cutoffIso, all_day: false },
      })?.rrule;
    expect(tail(true)).toBe('FREQ=DAILY;UNTIL=20261111T045959Z');
    expect(tail(false)).toBe('FREQ=DAILY;UNTIL=20261110T235958Z');
  });

  it('settles a touched rule on its own calendar where it goes to another (D4)', () => {
    // "This and all following" from 7 November with the repeat controls
    // touched (the interval made 2), the legacy end left as it was.
    const cutoffIso = '2026-11-07T00:00:00.000Z';
    const plan = cutOf(planSeriesSplit(legacyRow, cutoffIso, []));
    const touched = 'FREQ=DAILY;INTERVAL=2;UNTIL=20261110T235959Z';
    const tail = (endsByDate: boolean, intoAnotherCalendar: boolean) =>
      tailRecurrenceFor({
        endsByDate,
        intoAnotherCalendar,
        master: legacyRow,
        cutoffIso,
        plan,
        tail: { start: cutoffIso, all_day: false },
        opened: cutoffIso,
        rule: { form: touched, opened: legacy, touched: true },
      })?.rrule;
    // Written to another calendar: through its own date from one that stores
    // the end as a date, the cut 105a reads from any other.
    expect(tail(true, true)).toBe('FREQ=DAILY;INTERVAL=2;UNTIL=20261111T045959Z');
    expect(tail(false, true)).toBe('FREQ=DAILY;INTERVAL=2;UNTIL=20261110T235958Z');
    // Kept in its own calendar, an end nobody changed goes back as it was.
    expect(tail(true, false)).toBe(touched);
    expect(tail(false, false)).toBe(touched);
  });

  it('settles a whole series carried as a new one on the calendar it comes from', () => {
    expect(newSeriesRecurrence(legacyRow, [], true)).toEqual({
      ...legacyRow.recurrence,
      rrule: 'FREQ=DAILY;UNTIL=20261111T045959Z',
      exceptions: ['2026-11-05T00:00:00Z'],
    });
    expect(newSeriesRecurrence(legacyRow, [], false)).toEqual({
      ...legacyRow.recurrence,
      rrule: 'FREQ=DAILY;UNTIL=20261110T235958Z',
      exceptions: ['2026-11-05T00:00:00Z'],
    });
  });
});

// Stage 13, 95a: a whole-series save that changed the zone and then the date
// ("Zone, dann Datum") reads the series' rows at the slots their occurrences
// have on the new clock before it plans.
describe('rowsWithMovedSlots (95a)', () => {
  it('names a moved row at its new slot, compared as an instant, and leaves the others', () => {
    const moved = rowOf('2026-11-09T23:30:00Z', undefined, { title: 'Moved' } as Partial<RecurringRow>);
    const kept = rowOf('2026-11-16T23:30:00Z');
    const master = { ...weekly, id: 'ev-1' };
    const out = rowsWithMovedSlots([moved, kept, master], [
      { from: '2026-11-10T00:30:00+01:00', to: '2026-11-08T23:30:00Z' },
    ]);
    expect(out[0]).toEqual({ ...moved, id: 'ev-1::rid::2026-11-08T23:30:00Z' });
    expect(out[1]).toBe(kept);
    expect(out[2]).toBe(master);
    // Nothing moves without a move.
    expect(rowsWithMovedSlots([moved], [])).toEqual([moved]);
  });

  /** A series that lost its Berlin zone: Mondays 23:30 UTC from 2 November.
   *  The 16 November occurrence was changed, and Exchange lists its slot
   *  among the exceptions; the 23 November one was deleted, kept as a
   *  cancelled row as Google keeps it. */
  const lost = {
    id: 'ev-1',
    start: '2026-11-02T23:30:00.000Z',
    end: '2026-11-03T00:00:00.000Z',
    all_day: false,
    recurrence: {
      rrule: 'FREQ=WEEKLY;BYDAY=MO',
      exceptions: ['2026-11-16T23:30:00.000Z'],
    },
    tzid: null as string | null,
  };
  const rows = [
    rowOf('2026-11-16T23:30:00Z', {
      start: '2026-11-17T08:00:00.000Z',
      end: '2026-11-17T08:30:00.000Z',
    }),
    rowOf('2026-11-23T23:30:00Z', undefined, { cancelled: true }),
  ];

  it('keeps a changed occurrence from being read as a deletion on the new clock', () => {
    // Berlin as the rule says: every occurrence 1380 wall minutes back, onto
    // Monday 00:30 Berlin.
    const answer = seriesClockChange({
      rrule: lost.recurrence.rrule,
      start: lost.start,
      exceptions: lost.recurrence.exceptions,
      fromTzid: null,
      toTzid: 'Europe/Berlin',
      endsByDate: false,
    })?.asRule;
    if (answer?.outcome !== 'changed') throw new Error('the core gave no answer');
    expect(answer.movedMinutes).toBe(-1380);
    expect(answer.exceptions).toEqual(['2026-11-15T23:30:00Z']);
    const series = zoneAppliedSeries(lost, answer, { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
    const moves = zoneSlotMoves(lost, rows, 'Europe/Berlin', answer.movedMinutes, false);
    expect(moves).toEqual([
      { from: '2026-11-16T23:30:00Z', to: '2026-11-15T23:30:00Z' },
      { from: '2026-11-23T23:30:00Z', to: '2026-11-22T23:30:00Z' },
    ]);
    const plan = wholeOf(planSeriesSplit(series, series.start, rowsWithMovedSlots(rows, moves)));
    // The changed occurrence's slot is no deletion; the cancelled one is, at
    // its occurrence's new slot.
    expect(plan.deleted).toEqual(['2026-11-22T23:30:00.000Z']);
    expect(plan.standing).toEqual(['2026-11-15T23:30:00Z']);
    // Read at the slots they had, the changed occurrence was a deletion and
    // the cancelled one named no occurrence of the series.
    const unmoved = wholeOf(planSeriesSplit(series, series.start, rows));
    expect(unmoved.deleted).toContain('2026-11-15T23:30:00Z');
  });

  it('moves nothing for a master without a rule, or rows that name no slot', () => {
    expect(zoneSlotMoves({ ...lost, recurrence: null }, rows, 'Europe/Berlin', -1380, false)).toEqual([]);
    expect(zoneSlotMoves(lost, [{ ...lost, recurrence: null }], 'Europe/Berlin', -1380, false)).toEqual([]);
  });
});

// Step 3.7 (K8, DESIGN-event-time-zone.md): "this and all following" with a
// zone of its own. The tail is moved as a series of its own that starts at
// the cut, then written as the whole series is.
describe('answeredTail: the tail on the clock an answer chose (K8)', () => {
  /** A series that lost its Berlin zone: Mondays 23:30 UTC from 2 November,
   *  ten times. The 30 November occurrence was deleted; the 7 December one
   *  was changed, and Exchange lists its slot among the exceptions; the 14
   *  December one was deleted, kept as a cancelled row as Google keeps it. */
  const lost = {
    id: 'ev-1',
    start: '2026-11-02T23:30:00.000Z',
    end: '2026-11-03T00:00:00.000Z',
    all_day: false,
    recurrence: {
      rrule: 'FREQ=WEEKLY;BYDAY=MO;COUNT=10',
      exceptions: ['2026-11-30T23:30:00Z', '2026-12-07T23:30:00Z'],
    },
    tzid: null as string | null,
    end_tzid: null as string | null,
  };
  const rows = [
    rowOf('2026-12-07T23:30:00Z', {
      start: '2026-12-08T08:00:00.000Z',
      end: '2026-12-08T08:30:00.000Z',
    }),
    rowOf('2026-12-14T23:30:00Z', undefined, { cancelled: true }),
  ];
  const berlin = { tzid: 'Europe/Berlin' };
  /** Berlin as the rule says, asked as the editor asks it: at the cut, with
   *  the rule as the repeat field shows it (its COUNT from the series'
   *  first occurrence, 121) and the series' exceptions. */
  const answerAt = (cut: string) => {
    const answer = seriesClockChange({
      rrule: lost.recurrence.rrule,
      start: cut,
      exceptions: lost.recurrence.exceptions,
      fromTzid: null,
      toTzid: 'Europe/Berlin',
      endsByDate: false,
    })?.asRule;
    if (answer?.outcome !== 'changed') throw new Error('the core gave no answer');
    return nextZoneAnswer(null, answer);
  };
  /** A plan's deletions as instants: the core and the rows spell them
   *  differently (one instant, three spellings). */
  const deletedOf = (plan: WholeSeriesPlan) => plan.deleted.map((slot) => new Date(slot).toISOString());

  it('moves a cut tail onto the new clock, its deletions with it, and cuts its COUNT once', () => {
    const cut = '2026-11-16T23:30:00.000Z';
    const plan = cutOf(planSeriesSplit(lost, cut, rows));
    expect(plan.occurrencesBefore).toBe(2);
    const answer = answerAt(cut);
    // Every occurrence onto Monday 00:30 Berlin, a day less 60 minutes back.
    expect(answer.movedMinutes).toBe(-1380);
    const tail = answeredTail({
      master: lost,
      plan,
      cutoffIso: cut,
      rows,
      answer,
      ruleClock: berlin,
      endsByDate: false,
    });
    if (tail === undefined) throw new Error('no answered tail');
    expect(tail.series).toMatchObject({
      id: 'ev-1',
      start: '2026-11-15T23:30:00Z',
      end: '2026-11-16T00:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO;COUNT=8' },
      tzid: 'Europe/Berlin',
    });
    // The whole tail from its own start; the deleted and the cancelled
    // occurrences on the new clock, the changed one no deletion. A new
    // series keeps no exception for a row: the changed occurrence comes
    // back at its usual time, as after a split without a zone.
    expect(tail.plan).toMatchObject({ kind: 'whole', occurrencesBefore: 2, standing: [] });
    expect(deletedOf(tail.plan)).toEqual(['2026-11-29T23:30:00.000Z', '2026-12-13T23:30:00.000Z']);
    const written = (rule?: { form: string; opened: string; touched: boolean }) =>
      tailSeriesFor({
        master: tail.series,
        cutoffIso: tail.series.start,
        plan: tail.plan,
        tail: { start: tail.series.start, all_day: false },
        opened: tail.series.start,
        rule,
        whole: true,
        endsByDate: false,
      });
    const expected = {
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO;COUNT=8',
        exceptions: ['2026-11-29T23:30:00.000Z', '2026-12-13T23:30:00.000Z'],
      },
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    };
    // The rule as stored, and the answer's as the editor hands it on (the
    // series' COUNT): eight occurrences either way, never six.
    expect(written()).toEqual(expected);
    expect(written({ form: answer.rrule, opened: lost.recurrence.rrule, touched: true })).toEqual(expected);
  });

  it('keeps a changed occurrence standing where nothing comes before the cut', () => {
    const cut = lost.start;
    const plan = wholeOf(planSeriesSplit(lost, cut, rows));
    const tail = answeredTail({
      master: lost,
      plan,
      cutoffIso: cut,
      rows,
      answer: answerAt(cut),
      ruleClock: berlin,
      endsByDate: false,
    });
    if (tail === undefined) throw new Error('no answered tail');
    expect(tail.series).toMatchObject({
      start: '2026-11-01T23:30:00Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO;COUNT=10' },
      tzid: 'Europe/Berlin',
    });
    // Written in place: the row of the changed occurrence stands in for its
    // slot, now on the new clock, and keeps its exception (122).
    expect(tail.plan).toMatchObject({ kind: 'whole', occurrencesBefore: 0, standing: ['2026-12-06T23:30:00Z'] });
    expect(deletedOf(tail.plan)).toEqual(['2026-11-29T23:30:00.000Z', '2026-12-13T23:30:00.000Z']);
  });

  it('leaves the head its own rows: one changed before the cut is no occurrence of the tail', () => {
    const cut = '2026-11-16T23:30:00.000Z';
    const withHead = [
      rowOf('2026-11-09T23:30:00Z', { start: '2026-11-10T08:00:00.000Z', end: '2026-11-10T08:30:00.000Z' }),
      ...rows,
    ];
    const plan = cutOf(planSeriesSplit(lost, cut, withHead));
    const tail = answeredTail({
      master: lost,
      plan,
      cutoffIso: cut,
      rows: withHead,
      answer: answerAt(cut),
      ruleClock: berlin,
      endsByDate: false,
    });
    if (tail === undefined) throw new Error('no answered tail');
    // Planned as without that row: the head keeps it, the tail never sees it.
    expect(tail.plan).toMatchObject({ kind: 'whole', occurrencesBefore: 2, standing: [] });
    expect(deletedOf(tail.plan)).toEqual(['2026-11-29T23:30:00.000Z', '2026-12-13T23:30:00.000Z']);
  });

  it("never carries the head's deletion onto the moved tail's first occurrence", () => {
    // Mondays and Tuesdays 23:30 UTC from 26 October, the Monday of 2
    // November deleted. Berlin as the rule says moves each a day less an
    // hour back, so the tail cut at the Tuesday after it starts on the slot
    // of that deleted Monday, which the head keeps.
    const pair = {
      ...lost,
      start: '2026-10-26T23:30:00.000Z',
      end: '2026-10-27T00:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO,TU;COUNT=10', exceptions: ['2026-11-02T23:30:00Z'] },
    };
    const cut = '2026-11-03T23:30:00.000Z';
    const answer = (series: typeof pair) => {
      const changed = seriesClockChange({
        rrule: series.recurrence.rrule,
        start: cut,
        exceptions: series.recurrence.exceptions,
        fromTzid: null,
        toTzid: 'Europe/Berlin',
        endsByDate: false,
      })?.asRule;
      if (changed?.outcome !== 'changed') throw new Error('the core gave no answer');
      expect(changed.movedMinutes).toBe(-1380);
      return nextZoneAnswer(null, changed);
    };
    const tailOf = (series: typeof pair, seriesRows: typeof rows) => {
      const tail = answeredTail({
        master: series,
        plan: cutOf(planSeriesSplit(series, cut, seriesRows)),
        cutoffIso: cut,
        rows: seriesRows,
        answer: answer(series),
        ruleClock: berlin,
        endsByDate: false,
      });
      if (tail === undefined) throw new Error('no answered tail');
      return tail;
    };
    // Deleted by an exception, as most calendars keep it.
    const byException = tailOf(pair, []);
    expect(byException.series.start).toBe('2026-11-02T23:30:00Z');
    expect(byException.series.recurrence?.exceptions).toEqual([]);
    expect(deletedOf(byException.plan)).toEqual([]);
    // Deleted as a cancelled row, as Google keeps it.
    const byRow = tailOf({ ...pair, recurrence: { ...pair.recurrence, exceptions: [] } }, [
      rowOf('2026-11-02T23:30:00Z', undefined, { cancelled: true }),
    ]);
    expect(byRow.series.start).toBe('2026-11-02T23:30:00Z');
    expect(deletedOf(byRow.plan)).toEqual([]);
  });

  it("keeps a series of days' row spelled at UTC midnight, hours before the cut (within half a day)", () => {
    // Mondays all day from 2 November, at New York's midnight; the first
    // was changed, Exchange lists its slot among the exceptions and its row
    // is named by the date at UTC midnight (decision 95).
    const days = {
      ...lost,
      all_day: true,
      start: '2026-11-02T05:00:00.000Z',
      end: '2026-11-03T05:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO;COUNT=10', exceptions: ['2026-11-02T05:00:00Z'] },
    };
    const dayRows = [rowOf('2026-11-02T00:00:00Z', { start: '2026-11-03T05:00:00.000Z', end: '2026-11-04T05:00:00.000Z' }, { all_day: true })];
    const tail = answeredTail({
      master: days,
      plan: wholeOf(planSeriesSplit(days, days.start, dayRows)),
      cutoffIso: days.start,
      rows: dayRows,
      answer: null,
      ruleClock: berlin,
      endsByDate: false,
    });
    if (tail === undefined) throw new Error('no answered tail');
    // The row stands in for its occurrence; read as the head's, the
    // occurrence would be deleted.
    expect(tail.plan.standing).toHaveLength(1);
    expect(tail.plan.deleted).toEqual([]);
  });

  describe('an occurrence the answer moves before the kept start', () => {
    // Weekdays at 18:00 New York, onto Berlin as the rule says: weekdays at
    // midnight there. The rule's days do not follow its start, so the start
    // stays (Wednesday midnight in Berlin) and each occurrence goes 18 hours
    // back: the opened Tuesday onto Tuesday midnight, before that start.
    const weekdays = {
      ...lost,
      start: '2026-11-02T23:00:00.000Z',
      end: '2026-11-03T00:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR', exceptions: [] as string[] },
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    };
    const opened = '2026-11-10T23:00:00Z';
    const changed = (slot: string) =>
      rowOf(slot, {
        start: new Date(Date.parse(slot) + 3_600_000).toISOString(),
        end: new Date(Date.parse(slot) + 5_400_000).toISOString(),
      });
    const asRuleAt = (series: typeof weekdays, cut: string) => {
      const answer = seriesClockChange({
        rrule: series.recurrence.rrule,
        start: cut,
        exceptions: series.recurrence.exceptions,
        fromTzid: 'America/New_York',
        toTzid: 'Europe/Berlin',
        endsByDate: false,
      })?.asRule;
      if (answer?.outcome !== 'changed') throw new Error('the core gave no answer');
      expect(Date.parse(answer.start)).toBe(Date.parse(cut));
      expect(answer.movedMinutes).toBe(-1080);
      return nextZoneAnswer(null, answer);
    };

    it("plans the cut tail without the opened occurrence's changed row, kept or not among the exceptions", () => {
      // As Exchange keeps it (the slot among the exceptions, and a row) and
      // as Google does (a row only). The split writes the opened occurrence
      // anew; moved before the start, the row would not go along either.
      for (const exceptions of [[opened], []]) {
        const series = { ...weekdays, recurrence: { ...weekdays.recurrence, exceptions } };
        const seriesRows = [changed(opened)];
        const tail = answeredTail({
          master: series,
          plan: cutOf(planSeriesSplit(series, opened, seriesRows)),
          cutoffIso: opened,
          rows: seriesRows,
          answer: asRuleAt(series, opened),
          ruleClock: berlin,
          endsByDate: false,
        });
        if (tail === undefined) throw new Error('no answered tail');
        expect(Date.parse(tail.series.start)).toBe(Date.parse(opened));
        expect(tail.plan).toMatchObject({ kind: 'whole', deleted: [], standing: [] });
      }
    });

    it('lets a row moved before the start go, and keeps those after it', () => {
      // The series begins at the opened Tuesday; it and the Thursday after it
      // were changed, as Exchange keeps them.
      const thursday = '2026-11-12T23:00:00Z';
      const series = {
        ...weekdays,
        start: '2026-11-10T23:00:00.000Z',
        end: '2026-11-11T00:00:00.000Z',
        recurrence: { ...weekdays.recurrence, exceptions: [opened, thursday] },
      };
      const seriesRows = [changed(opened), changed(thursday)];
      const tail = answeredTail({
        master: series,
        plan: wholeOf(planSeriesSplit(series, series.start, seriesRows)),
        cutoffIso: series.start,
        rows: seriesRows,
        answer: asRuleAt(series, series.start),
        ruleClock: berlin,
        endsByDate: false,
      });
      if (tail === undefined) throw new Error('no answered tail');
      // The Thursday stands at Thursday midnight in Berlin; the Tuesday's
      // row names no occurrence of the moved series and is no deletion, of
      // the plan or of the series.
      expect(tail.plan).toMatchObject({ kind: 'whole', deleted: [] });
      expect(tail.plan.standing.map((slot) => new Date(slot).toISOString())).toEqual(['2026-11-11T23:00:00.000Z']);
      expect(tail.series.recurrence?.exceptions.map((slot) => new Date(slot).toISOString())).toEqual([
        '2026-11-11T23:00:00.000Z',
      ]);
    });
  });

  it('moves no row where the zone came without an answer: the tail keeps its instants', () => {
    const cut = lost.start;
    const tail = answeredTail({
      master: lost,
      plan: wholeOf(planSeriesSplit(lost, cut, rows)),
      cutoffIso: cut,
      rows,
      answer: null,
      ruleClock: berlin,
      endsByDate: false,
    });
    if (tail === undefined) throw new Error('no answered tail');
    expect(tail.series).toMatchObject({ start: lost.start, recurrence: lost.recurrence, tzid: 'Europe/Berlin' });
    // Every slot where it was: the changed occurrence stands, the deleted
    // and the cancelled ones stay deleted.
    expect(tail.plan).toMatchObject({ kind: 'whole', occurrencesBefore: 0, standing: ['2026-12-07T23:30:00Z'] });
    expect(deletedOf(tail.plan)).toEqual(['2026-11-30T23:30:00.000Z', '2026-12-14T23:30:00.000Z']);
  });

  it('is nothing where the rule clock did not change', () => {
    const cut = '2026-11-16T23:30:00.000Z';
    const plan = cutOf(planSeriesSplit(lost, cut, rows));
    expect(
      answeredTail({
        master: lost,
        plan,
        cutoffIso: cut,
        rows,
        answer: null,
        ruleClock: null,
        endsByDate: false,
      }),
    ).toBeUndefined();
  });

  it('reads the tail as stored after a cut too', () => {
    const cut = '2026-11-16T23:30:00.000Z';
    const plan = cutOf(planSeriesSplit(lost, cut, rows));
    expect(seriesFromCut(lost, plan, cut)).toEqual({
      ...lost,
      start: cut,
      end: '2026-11-17T00:00:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO;COUNT=8',
        exceptions: ['2026-11-30T23:30:00Z', '2026-12-14T23:30:00.000Z'],
      },
      tzid: null,
    });
  });
});
