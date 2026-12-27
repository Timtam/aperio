import { describe, expect, it } from 'vitest';

import {
  answeredTail,
  futureCarryFor,
  futureCarryRow,
  onDayNamedBy,
  planSeriesSplit,
  tailZoneMove,
  type CarryableFields,
  type CarryField,
  type ZoneAnswer,
} from '@aperio/shared';

/**
 * "Diesen und alle folgenden", carried to one copy (DESIGN-event-time-zone.md,
 * 3.8c: K5, K8, K13), through the real core: where each copy is cut, how a
 * copy's tail is written where the series' tail moved onto another clock
 * (the series and the copy each asked from its own cut), what a copy that
 * cannot take the zone and a single copy get, and the zones an end changed
 * alone or a turn to times of day give a copy's tail.
 */

const BERLIN = 'Europe/Berlin';
const NEW_YORK = 'America/New_York';
const LONDON = 'Europe/London';
/** The series' cut: its third Monday, 10:00 in Berlin. */
const CUT = '2026-11-16T09:00:00.000Z';
const TODAY = '2026-11-28T12:00:00Z';
const HOUR = 60 * 60 * 1000;
const at = (iso: string) => Date.parse(iso);

interface Row extends CarryableFields {
  id: string;
  calendar_id: string;
  recurrence: { rrule: string; exceptions: string[] } | null;
  tzid?: string | null;
  end_tzid?: string | null;
  reminders?: string[];
}

/** A weekly Monday series at 10:00 in Berlin, ten from 2 November, with a
 *  reminder of its own. */
const series = (over: Partial<Row> = {}): Row => ({
  id: 'copy-1',
  calendar_id: 'cal-copy',
  title: 'Wochenplanung',
  start: '2026-11-02T09:00:00.000Z',
  end: '2026-11-02T10:00:00.000Z',
  all_day: false,
  location: 'Raum 3',
  description: null,
  recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] },
  tzid: BERLIN,
  end_tzid: BERLIN,
  reminders: ['-PT30M'],
  ...over,
});

const anchor = series({ id: 'anchor', calendar_id: 'cal-anchor', reminders: [] });

/** "Diesen und alle folgenden" from `cut`, onto New York with the instants
 *  kept (or the wall time, 10:00 there), then moved `later` minutes and made
 *  `longer` minutes longer, its end's zone `endTzid`: the tail as the editor
 *  writes it, and the move the carry reads. */
function tailMoved(
  options: { cut?: string; later?: number; keepWall?: boolean; longer?: number; endTzid?: string } = {},
) {
  const { cut = CUT, later = 0, keepWall = false, longer = 0, endTzid = NEW_YORK } = options;
  const plan = planSeriesSplit(anchor, cut, []);
  if (plan === null) throw new Error('plan');
  const answer: ZoneAnswer = {
    start: keepWall ? new Date(Date.parse(cut) + 6 * HOUR).toISOString() : cut,
    rrule: 'FREQ=WEEKLY;COUNT=10',
    exceptions: [],
    movedMinutes: keepWall ? 0 : -360,
  };
  const answered = answeredTail({
    master: anchor,
    plan,
    cutoffIso: cut,
    rows: [],
    answer,
    ruleClock: { tzid: NEW_YORK },
    endsByDate: false,
  });
  if (answered === undefined) throw new Error('answered');
  const shift = later * 60 * 1000;
  const saved = {
    ...answered.series,
    start: new Date(Date.parse(answered.series.start) + shift).toISOString(),
    end: new Date(Date.parse(answered.series.end) + shift + longer * 60 * 1000).toISOString(),
    end_tzid: endTzid,
  };
  const move = tailZoneMove({ master: anchor, plan, cutoffIso: cut, saved, answer });
  if (move === null) throw new Error('move');
  const before: CarryableFields = { ...anchor, start: cut, end: new Date(Date.parse(cut) + HOUR).toISOString() };
  const after: CarryableFields = {
    ...before,
    title: 'Wochenplanung kurz',
    start: saved.start,
    end: saved.end,
    zone: { tzid: NEW_YORK, end_tzid: endTzid },
  };
  // As the plan compares: instants against the occurrence as it stood.
  const changed: CarryField[] = ['start_zone', 'title'];
  if (endTzid !== BERLIN) changed.push('end_zone');
  if (at(after.start) !== at(before.start)) changed.push('start');
  if (at(after.end) !== at(before.end)) changed.push('end');
  return { move, before, after, changed };
}

const device = { zone: BERLIN, unusable: [] };

describe('tailZoneMove', () => {
  it('is the tail as stored and as saved, from the cut', () => {
    const { move } = tailMoved();
    expect(move).toMatchObject({
      anchorBefore: { rrule: 'FREQ=WEEKLY;COUNT=8', tzid: BERLIN },
      anchorAfter: { rrule: 'FREQ=WEEKLY;COUNT=8', tzid: NEW_YORK },
      appliedStart: CUT,
      movedMinutes: -360,
    });
    expect(at(move.anchorBefore.start)).toBe(at(CUT));
  });

  it('is null where the clock did not change or nothing was answered', () => {
    const plan = planSeriesSplit(anchor, CUT, []);
    if (plan === null) throw new Error('plan');
    const answer: ZoneAnswer = { start: CUT, rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [], movedMinutes: 0 };
    const stays = { ...anchor, start: CUT, end: '2026-11-16T10:00:00.000Z' };
    expect(tailZoneMove({ master: anchor, plan, cutoffIso: CUT, saved: stays, answer })).toBeNull();
    const moved = { ...stays, tzid: NEW_YORK, end_tzid: NEW_YORK };
    expect(tailZoneMove({ master: anchor, plan, cutoffIso: CUT, saved: moved, answer: null })).toBeNull();
  });
});

describe('futureCarryFor, where the tail moved onto another clock (K5, K8)', () => {
  it("writes a true copy's tail on the new clock, its COUNT cut once", () => {
    const { move, before, after, changed } = tailMoved();
    const carry = futureCarryFor({
      copy: series(),
      cutoffIso: CUT,
      rows: [],
      calendar: {},
      before,
      after,
      changed,
      repeats: true,
      zoneMove: move,
      today: TODAY,
      device,
    });
    expect(carry).toMatchObject({
      kind: 'split',
      plan: { kind: 'cut' },
      verdict: { outcome: 'changed', shiftMinutes: -360 },
    });
    if (carry.kind !== 'split') throw new Error('split');
    expect(at(carry.cut)).toBe(at(CUT));
    expect(carry.row).toMatchObject({
      id: 'copy-1',
      title: 'Wochenplanung kurz',
      location: 'Raum 3',
      reminders: ['-PT30M'],
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=8' },
      tzid: NEW_YORK,
      end_tzid: NEW_YORK,
    });
    expect(at(carry.row.start)).toBe(at(CUT));
    expect(at(carry.row.end)).toBe(at(CUT) + HOUR);
  });

  it('cuts a copy an hour later at its own occurrence, and keeps its distance', () => {
    const { move, before, after, changed } = tailMoved();
    const carry = futureCarryFor({
      copy: series({ start: '2026-11-02T10:00:00.000Z', end: '2026-11-02T11:00:00.000Z' }),
      cutoffIso: CUT,
      rows: [],
      calendar: {},
      before,
      after,
      changed,
      repeats: true,
      zoneMove: move,
      today: TODAY,
    });
    if (carry.kind !== 'split') throw new Error(carry.kind);
    expect(at(carry.cut)).toBe(at(CUT) + HOUR);
    expect(at(carry.row.start)).toBe(at(CUT) + HOUR);
    expect(carry.row).toMatchObject({ recurrence: { rrule: 'FREQ=WEEKLY;COUNT=8' }, tzid: NEW_YORK });
  });

  it('gives a copy off the series\' days the texts only, on its own clock (146a)', () => {
    const { move, before, after, changed } = tailMoved();
    const fortnightly = series({
      start: '2026-11-09T09:00:00.000Z',
      end: '2026-11-09T10:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;INTERVAL=2;COUNT=5', exceptions: [] },
    });
    const ask = (fields: CarryField[]) =>
      futureCarryFor({
        copy: fortnightly,
        cutoffIso: CUT,
        rows: [],
        calendar: {},
        before,
        after,
        changed: fields,
        repeats: true,
        zoneMove: move,
        today: TODAY,
      });
    const carry = ask(changed);
    expect(carry).toMatchObject({
      kind: 'split',
      verdict: { outcome: 'refused', reason: 'off_pattern' },
      row: { title: 'Wochenplanung kurz', tzid: BERLIN, end_tzid: BERLIN },
    });
    if (carry.kind !== 'split') throw new Error(carry.kind);
    // Its own cut, a week after the series'.
    expect(at(carry.row.start)).toBe(at('2026-11-23T09:00:00.000Z'));
    // Without a text nothing reaches it, and it is still cut there: so it
    // joins the tail's group, as every copy did.
    const bare = ask(['start_zone', 'end_zone']);
    expect(bare).toMatchObject({
      kind: 'split',
      verdict: { outcome: 'refused', reason: 'off_pattern' },
      row: { title: 'Wochenplanung', tzid: BERLIN, end_tzid: BERLIN },
    });
    if (bare.kind !== 'split') throw new Error(bare.kind);
    expect(at(bare.row.start)).toBe(at('2026-11-23T09:00:00.000Z'));
    expect(at(bare.row.end)).toBe(at('2026-11-23T10:00:00.000Z'));
  });

  it("keeps a copy's times and zone where its calendar cannot store the new one", () => {
    // Moved an hour after the zone answer, too: its times stay all the same.
    const { move, before, after, changed } = tailMoved({ later: 60 });
    const carry = futureCarryFor({
      copy: series(),
      cutoffIso: CUT,
      rows: [],
      calendar: { time_zones: [BERLIN] },
      before,
      after,
      changed,
      repeats: true,
      zoneMove: move,
      today: TODAY,
    });
    expect(carry).toMatchObject({
      kind: 'split',
      verdict: { outcome: 'refused', reason: 'zone_not_storable' },
      row: { title: 'Wochenplanung kurz', tzid: BERLIN, recurrence: { rrule: 'FREQ=WEEKLY;COUNT=8' } },
    });
    if (carry.kind !== 'split') throw new Error(carry.kind);
    expect(at(carry.row.start)).toBe(at(CUT));
  });

  it('rewrites the whole copy from the first occurrence, with its shift (95a)', () => {
    const first = '2026-11-02T09:00:00.000Z';
    const { move, before, after, changed } = tailMoved({ cut: first });
    const carry = futureCarryFor({
      copy: series(),
      cutoffIso: first,
      rows: [],
      calendar: {},
      before,
      after,
      changed,
      repeats: true,
      zoneMove: move,
      today: TODAY,
    });
    expect(carry).toMatchObject({
      kind: 'whole',
      shiftMinutes: -360,
      row: {
        id: 'copy-1',
        recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] },
        tzid: NEW_YORK,
        end_tzid: NEW_YORK,
      },
    });
    if (carry.kind !== 'whole') throw new Error(carry.kind);
    expect(at(carry.row.start)).toBe(at(first));
    expect(at(carry.row.end)).toBe(at(first) + HOUR);
  });

  it("moves a copy's deletions after the cut with the shift a later move adds", () => {
    // Berlin 10:00 on 30 November is deleted; the tail onto New York with
    // the instants kept, then an hour later: -300 wall minutes, 05:00 there.
    const { move, before, after, changed } = tailMoved({ later: 60 });
    const carry = futureCarryFor({
      copy: series({
        recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: ['2026-11-30T09:00:00.000Z'] },
      }),
      cutoffIso: CUT,
      rows: [],
      calendar: {},
      before,
      after,
      changed,
      repeats: true,
      zoneMove: move,
      today: TODAY,
    });
    expect(carry).toMatchObject({ kind: 'split', verdict: { outcome: 'changed', shiftMinutes: -300 } });
    if (carry.kind !== 'split') throw new Error(carry.kind);
    expect(at(carry.row.start)).toBe(at(CUT) + HOUR);
    expect(carry.row.recurrence?.rrule).toBe('FREQ=WEEKLY;COUNT=8');
    expect(carry.row.recurrence?.exceptions.map(at)).toEqual([at('2026-11-30T10:00:00.000Z')]);
  });

  it('gives a single copy your own move and the texts, not the zone (K13)', () => {
    const single = series({
      id: 'single',
      start: CUT,
      end: '2026-11-16T10:00:00.000Z',
      recurrence: null,
    });
    const ask = (later: number, keepWall = false) => {
      const { move, before, after, changed } = tailMoved({ later, keepWall });
      return futureCarryFor({
        copy: single,
        cutoffIso: CUT,
        rows: [],
        calendar: {},
        before,
        after,
        changed,
        repeats: true,
        zoneMove: move,
        today: TODAY,
      });
    };
    const still = ask(0);
    expect(still).toMatchObject({
      kind: 'single',
      verdict: { outcome: 'refused', reason: 'not_a_series' },
      row: { title: 'Wochenplanung kurz', tzid: BERLIN, end_tzid: BERLIN, recurrence: null },
    });
    if (still.kind !== 'single') throw new Error(still.kind);
    // The zone answers kept the instants: no move of yours, none for it.
    expect(at(still.row.start)).toBe(at(CUT));
    const later = ask(60);
    if (later.kind !== 'single') throw new Error(later.kind);
    expect(at(later.row.start)).toBe(at(CUT) + HOUR);
    expect(at(later.row.end)).toBe(at(CUT) + 2 * HOUR);
    // The zone answers kept the wall time, moving the series six hours on:
    // the move is the zone's, not yours, and the single stays.
    const wall = ask(0, true);
    if (wall.kind !== 'single') throw new Error(wall.kind);
    expect(at(wall.row.start)).toBe(at(CUT));
    const wallLater = ask(60, true);
    if (wallLater.kind !== 'single') throw new Error(wallLater.kind);
    expect(at(wallLater.row.start)).toBe(at(CUT) + HOUR);
    expect(still).toMatchObject({ zones: { tzid: BERLIN, end_tzid: BERLIN } });
  });

  it('keeps a single copy of its own length where the answers alone moved the series (K13)', () => {
    // The walk over: a quarter of an hour before the series, until its end.
    const single = series({
      id: 'single',
      start: '2026-11-16T08:45:00.000Z',
      end: '2026-11-16T10:00:00.000Z',
      recurrence: null,
    });
    const ask = (later: number) => {
      const { move, before, after, changed } = tailMoved({ later, keepWall: true });
      return futureCarryFor({
        copy: single,
        cutoffIso: CUT,
        rows: [],
        calendar: {},
        before,
        after,
        changed,
        repeats: true,
        zoneMove: move,
        today: TODAY,
      });
    };
    const wall = ask(0);
    if (wall.kind !== 'single') throw new Error(wall.kind);
    expect(at(wall.row.start)).toBe(at(single.start));
    expect(at(wall.row.end)).toBe(at(single.end));
    // Moved back to where it stood after the answers moved it six hours on:
    // that move is yours, measured from them.
    const back = ask(-360);
    if (back.kind !== 'single') throw new Error(back.kind);
    expect(at(back.row.start)).toBe(at(single.start) - 6 * HOUR);
    // With the series' length, as a move without a zone change gives it.
    expect(at(back.row.end)).toBe(at(single.start) - 5 * HOUR);
  });

  it("writes a true copy at the series' new wall time where the answers kept it", () => {
    const { move, before, after, changed } = tailMoved({ keepWall: true });
    const carry = futureCarryFor({
      copy: series(),
      cutoffIso: CUT,
      rows: [],
      calendar: {},
      before,
      after,
      changed,
      repeats: true,
      zoneMove: move,
      today: TODAY,
    });
    expect(carry).toMatchObject({
      kind: 'split',
      verdict: { outcome: 'changed', shiftMinutes: 0 },
      row: { recurrence: { rrule: 'FREQ=WEEKLY;COUNT=8' }, tzid: NEW_YORK },
    });
    if (carry.kind !== 'split') throw new Error(carry.kind);
    expect(at(carry.row.start)).toBe(at(CUT) + 6 * HOUR);
  });

  it('takes a new length with the zone', () => {
    const { move, before, after, changed } = tailMoved({ longer: 30 });
    expect(move.newLengthMs).toBe(90 * 60 * 1000);
    const carry = futureCarryFor({
      copy: series(),
      cutoffIso: CUT,
      rows: [],
      calendar: {},
      before,
      after,
      changed,
      repeats: true,
      zoneMove: move,
      today: TODAY,
    });
    if (carry.kind !== 'split') throw new Error(carry.kind);
    expect(at(carry.row.start)).toBe(at(CUT));
    expect(at(carry.row.end)).toBe(at(CUT) + 90 * 60 * 1000);
  });

  it('keeps an end of its own where only the start moved onto another clock (E7)', () => {
    const { move, before, after, changed } = tailMoved({ endTzid: BERLIN });
    const carry = futureCarryFor({
      copy: series({ end_tzid: LONDON }),
      cutoffIso: CUT,
      rows: [],
      calendar: {},
      before,
      after,
      changed,
      repeats: true,
      zoneMove: move,
      today: TODAY,
    });
    expect(carry).toMatchObject({
      kind: 'split',
      verdict: { outcome: 'changed', tzid: NEW_YORK, end_tzid: LONDON },
      row: { tzid: NEW_YORK, end_tzid: LONDON },
    });
  });

  it('names a copy with nothing left at the cut', () => {
    const { move, before, after, changed } = tailMoved();
    expect(
      futureCarryFor({
        copy: series({ recurrence: { rrule: 'FREQ=WEEKLY;COUNT=2', exceptions: [] } }),
        cutoffIso: CUT,
        rows: [],
        calendar: {},
        before,
        after,
        changed,
        repeats: true,
        zoneMove: move,
        today: TODAY,
      }),
    ).toEqual({ kind: 'none', reason: 'no_occurrence', verdict: null });
  });

  it('names a cut that is no instant as unreadable, not as no occurrence', () => {
    const { move, before, after, changed } = tailMoved();
    const ask = (cutoffIso: string, copy: Row) =>
      futureCarryFor({
        copy,
        cutoffIso,
        rows: [],
        calendar: {},
        before,
        after,
        changed,
        repeats: true,
        zoneMove: move,
        today: TODAY,
      });
    expect(ask('irgendwann', series())).toEqual({ kind: 'none', reason: 'unreadable', verdict: null });
    expect(ask(CUT, series({ id: 'single', end: 'irgendwann', recurrence: null }))).toEqual({
      kind: 'none',
      reason: 'unreadable',
      verdict: null,
    });
  });
});

describe('futureCarryFor, where no clock moved', () => {
  const before: CarryableFields = { ...anchor, start: CUT, end: '2026-11-16T10:00:00.000Z' };

  it("gives a copy's tail an end changed alone (E7)", () => {
    const carry = futureCarryFor({
      copy: series(),
      cutoffIso: CUT,
      rows: [],
      calendar: {},
      before,
      after: { ...before, zone: { tzid: BERLIN, end_tzid: LONDON } },
      changed: ['end_zone'],
      repeats: true,
      zoneMove: null,
      today: TODAY,
      device,
    });
    expect(carry).toMatchObject({
      kind: 'split',
      verdict: { outcome: 'changed', tzid: BERLIN, end_tzid: LONDON },
      row: { tzid: BERLIN, end_tzid: LONDON, recurrence: { rrule: 'FREQ=WEEKLY;COUNT=8' } },
    });
  });

  it("carries a change without a zone as before, the copy's zones kept", () => {
    const carry = futureCarryFor({
      copy: series(),
      cutoffIso: CUT,
      rows: [],
      calendar: {},
      before,
      after: { ...before, title: 'Wochenplanung kurz' },
      changed: ['title'],
      repeats: true,
      zoneMove: null,
      today: TODAY,
      device,
    });
    expect(carry).toMatchObject({
      kind: 'split',
      verdict: { outcome: 'unchanged' },
      row: { title: 'Wochenplanung kurz', tzid: BERLIN, end_tzid: BERLIN },
    });
  });

  it('takes the occurrences changed on their own along where the copy keeps its times', () => {
    const own = (slot: string) =>
      series({ id: `copy-1::rid::${slot}`, start: slot, title: 'Rückblick', recurrence: null });
    const rows = [own('2026-11-09T09:00:00.000Z'), own('2026-11-30T09:00:00.000Z')];
    const takes = { recurrence_capabilities: { takes_changed_occurrences: true } };
    const carried = (after: Partial<CarryableFields>, calendar: object, more: string[] = []) => {
      const [changed] = [Object.keys(after) as CarryField[]];
      const carry = futureCarryFor({
        copy: series(),
        cutoffIso: CUT,
        rows: [...rows, ...more.map(own)],
        calendar,
        before,
        after: { ...before, ...after },
        changed,
        repeats: true,
        zoneMove: null,
        today: TODAY,
        device,
      });
      if (carry.kind !== 'split') throw new Error('split');
      return [carry.changed.map((row) => row.start), carry.lost];
    };
    const title = { title: 'Wochenplanung kurz' };
    expect(carried(title, takes)).toEqual([['2026-11-30T09:00:00.000Z'], 0]);
    expect(carried(title, {})).toEqual([[], 1]);
    const later = { start: '2026-11-16T10:00:00.000Z', end: '2026-11-16T11:00:00.000Z' };
    expect(carried(later, takes)).toEqual([[], 1]);
    // The copy's own one at the cut: the new part begins with what its series has there.
    expect(carried(title, takes, [CUT])).toEqual([['2026-11-30T09:00:00.000Z'], 1]);
  });

  it('writes a copy nothing reaches as it is, cut there (whole, single)', () => {
    const first = '2026-11-02T09:00:00.000Z';
    const at2 = (copy: Row, cutoffIso: string) =>
      futureCarryFor({
        copy,
        cutoffIso,
        rows: [],
        calendar: {},
        before: { ...anchor, start: cutoffIso, end: new Date(at(cutoffIso) + HOUR).toISOString() },
        after: {
          ...anchor,
          start: cutoffIso,
          end: new Date(at(cutoffIso) + HOUR).toISOString(),
          zone: { tzid: NEW_YORK, end_tzid: NEW_YORK },
        },
        changed: ['start_zone', 'end_zone'],
        repeats: true,
        zoneMove: null,
        today: TODAY,
        device,
      });
    expect(at2(series(), first)).toMatchObject({
      kind: 'whole',
      row: { title: 'Wochenplanung', tzid: BERLIN, recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10' } },
    });
    expect(
      at2(series({ id: 'single', start: CUT, end: '2026-11-16T10:00:00.000Z', recurrence: null }), CUT),
    ).toMatchObject({
      kind: 'single',
      verdict: { outcome: 'refused', reason: 'not_a_series' },
      row: { title: 'Wochenplanung', start: CUT },
      zones: { tzid: BERLIN, end_tzid: BERLIN },
    });
  });

  it('gives a single copy the times, not an end zone of a series (K4)', () => {
    const carry = futureCarryFor({
      copy: series({ id: 'single', start: CUT, end: '2026-11-16T10:00:00.000Z', recurrence: null }),
      cutoffIso: CUT,
      rows: [],
      calendar: {},
      before,
      after: { ...before, end: '2026-11-16T10:30:00.000Z', zone: { tzid: BERLIN, end_tzid: LONDON } },
      changed: ['end_zone', 'end'],
      repeats: true,
      zoneMove: null,
      today: TODAY,
      device,
    });
    expect(carry).toMatchObject({
      kind: 'single',
      verdict: { outcome: 'refused', reason: 'not_a_series' },
      zones: { tzid: BERLIN, end_tzid: BERLIN },
    });
    if (carry.kind !== 'single') throw new Error(carry.kind);
    expect(at(carry.row.end)).toBe(at('2026-11-16T10:30:00.000Z'));
  });

  it('gives the zones to a single, not a series, where the tail stopped repeating (K4)', () => {
    const ask = (copy: Row) =>
      futureCarryFor({
        copy,
        cutoffIso: CUT,
        rows: [],
        calendar: {},
        before,
        after: { ...before, zone: { tzid: BERLIN, end_tzid: LONDON } },
        changed: ['end_zone'],
        repeats: false,
        zoneMove: null,
        today: TODAY,
        device,
      });
    expect(ask(series())).toMatchObject({
      kind: 'split',
      verdict: { outcome: 'refused', reason: 'a_series' },
      row: { tzid: BERLIN, end_tzid: BERLIN },
    });
    expect(
      ask(series({ id: 'single', start: CUT, end: '2026-11-16T10:00:00.000Z', recurrence: null })),
    ).toMatchObject({
      kind: 'single',
      verdict: { outcome: 'changed', tzid: BERLIN, end_tzid: LONDON },
      zones: { tzid: BERLIN, end_tzid: LONDON },
    });
  });

  it('names a copy whose rule cannot move with its new date (193)', () => {
    // The second Monday of each month, moved a day on: no second Monday.
    const carry = futureCarryFor({
      copy: series({
        start: '2026-11-09T09:00:00.000Z',
        end: '2026-11-09T10:00:00.000Z',
        recurrence: { rrule: 'FREQ=MONTHLY;BYDAY=2MO;COUNT=6', exceptions: [] },
      }),
      cutoffIso: CUT,
      rows: [],
      calendar: {},
      before,
      after: { ...before, start: '2026-11-17T09:00:00.000Z', end: '2026-11-17T10:00:00.000Z' },
      changed: ['start', 'end'],
      repeats: true,
      zoneMove: null,
      today: TODAY,
      device,
    });
    expect(carry).toMatchObject({
      kind: 'none',
      reason: 'rule_cannot_move',
      verdict: { outcome: 'unchanged' },
    });
    if (carry.kind !== 'none' || carry.reason !== 'rule_cannot_move') throw new Error(carry.kind);
    expect(carry.rule).toBeTruthy();
  });

  describe('a copy turning timed with the series', () => {
    const allDay = (): Row =>
      series({
        start: '2026-11-02T00:00:00.000Z',
        end: '2026-11-03T00:00:00.000Z',
        all_day: true,
        tzid: null,
        end_tzid: null,
      });
    const allDayBefore: CarryableFields = {
      ...before,
      start: '2026-11-16T00:00:00.000Z',
      end: '2026-11-17T00:00:00.000Z',
      all_day: true,
    };
    const timed: CarryableFields = {
      ...allDayBefore,
      start: '2026-11-16T14:00:00.000Z',
      end: '2026-11-16T15:00:00.000Z',
      all_day: false,
      title: 'Wochenplanung kurz',
      zone: { tzid: NEW_YORK, end_tzid: NEW_YORK },
    };
    const turning: CarryField[] = ['start', 'end', 'all_day', 'title'];
    const ask = (
      calendar: { time_zones?: 'all' | 'none' | string[] },
      copy: Row = allDay(),
      after: CarryableFields = timed,
    ) =>
      futureCarryFor({
        copy,
        cutoffIso: '2026-11-16T00:00:00.000Z',
        rows: [],
        calendar,
        before: allDayBefore,
        after,
        changed: turning,
        repeats: true,
        zoneMove: null,
        today: TODAY,
        device,
      });

    it("takes the series' zones and its new times (T10)", () => {
      const carry = ask({});
      expect(carry).toMatchObject({
        kind: 'split',
        verdict: { outcome: 'changed', tzid: NEW_YORK, end_tzid: NEW_YORK },
        row: { all_day: false, tzid: NEW_YORK, end_tzid: NEW_YORK, title: 'Wochenplanung kurz' },
      });
      if (carry.kind !== 'split') throw new Error(carry.kind);
      // Its new hour, not midnight a day later for a whole day.
      expect(at(carry.row.start)).toBe(at('2026-11-16T14:00:00.000Z'));
      expect(at(carry.row.end)).toBe(at('2026-11-16T15:00:00.000Z'));
      // Each edge its own: the start's and the end's zone as the series has
      // them now.
      const own = ask({}, allDay(), { ...timed, zone: { tzid: NEW_YORK, end_tzid: LONDON } });
      expect(own).toMatchObject({ row: { tzid: NEW_YORK, end_tzid: LONDON } });
    });

    it('stays all-day with the texts where its calendar cannot take them (K12)', () => {
      const carry = ask({ time_zones: [BERLIN] });
      expect(carry).toMatchObject({
        kind: 'split',
        verdict: { outcome: 'refused', reason: 'zone_not_storable' },
        row: { all_day: true, title: 'Wochenplanung kurz', recurrence: { rrule: 'FREQ=WEEKLY;COUNT=8' } },
      });
      if (carry.kind !== 'split') throw new Error(carry.kind);
      expect(at(carry.row.start)).toBe(at('2026-11-16T00:00:00.000Z'));
      expect(at(carry.row.end)).toBe(at('2026-11-17T00:00:00.000Z'));
    });

    it("gives a single turning timed with the series a new event's zone (K4, K12)", () => {
      const single = series({
        id: 'single',
        start: '2026-11-16T00:00:00.000Z',
        end: '2026-11-17T00:00:00.000Z',
        all_day: true,
        recurrence: null,
        tzid: null,
        end_tzid: null,
      });
      const carry = ask({}, single);
      expect(carry).toMatchObject({
        kind: 'single',
        verdict: { outcome: 'onDefault', reason: 'not_a_series', tzid: BERLIN },
        zones: { tzid: BERLIN, end_tzid: BERLIN },
        row: { all_day: false },
      });
      if (carry.kind !== 'single') throw new Error(carry.kind);
      expect(at(carry.row.start)).toBe(at('2026-11-16T14:00:00.000Z'));
    });
  });
});

describe('futureCarryRow, where the series turned all-day or got times of day (3.8c)', () => {
  // The device's own days: local midnights, local hours.
  const local = (month: number, day: number, hour = 0) =>
    new Date(2026, month - 1, day, hour).toISOString();
  const row = (start: string, end: string, all_day: boolean): CarryableFields => ({
    title: 'Wochenplanung',
    start,
    end,
    all_day,
    location: null,
    description: null,
  });
  const turning: CarryField[] = ['start', 'end', 'all_day'];

  it('keeps a copy of the other kind on its own day, at the new hour', () => {
    // A meeting at 14:00 made all-day; its all-day copy stays on Monday, not
    // on Sunday, whose midnight a gap of fourteen hours rounds to.
    const allDayCopy = row(local(8, 10), local(8, 11), true);
    expect(
      futureCarryRow(
        allDayCopy,
        local(8, 10),
        row(local(8, 10, 14), local(8, 10, 15), false),
        row(local(8, 10), local(8, 11), true),
        turning,
      ),
    ).toMatchObject({ all_day: true, start: local(8, 10), end: local(8, 11) });
    // An all-day series given 14:00; its copy at 13:00 is at 14:00 that day,
    // not the next one.
    const meeting = row(local(8, 10, 13), local(8, 10, 14), false);
    expect(
      futureCarryRow(
        meeting,
        local(8, 10, 13),
        row(local(8, 10), local(8, 11), true),
        row(local(8, 10, 14), local(8, 10, 15), false),
        turning,
      ),
    ).toMatchObject({ all_day: false, start: local(8, 10, 14), end: local(8, 10, 15) });
  });

  it('counts the days between the cuts on the calendar, across summer time', () => {
    // Cut two weeks later, past the end of summer time in Berlin and New
    // York: the new hour there, and that day's midnight.
    expect(
      futureCarryRow(
        row(local(11, 2), local(11, 3), true),
        local(11, 2),
        row(local(10, 19), local(10, 20), true),
        row(local(10, 19, 14), local(10, 19, 15), false),
        turning,
      ),
    ).toMatchObject({ all_day: false, start: local(11, 2, 14), end: local(11, 2, 15) });
    expect(
      futureCarryRow(
        row(local(11, 2, 9), local(11, 2, 10), false),
        local(11, 2, 9),
        row(local(10, 19, 9), local(10, 19, 10), false),
        row(local(10, 19), local(10, 20), true),
        turning,
      ),
    ).toMatchObject({ all_day: true, start: local(11, 2), end: local(11, 3) });
  });

  it('is null where the series before cannot be read', () => {
    expect(
      futureCarryRow(
        row(local(8, 10), local(8, 11), true),
        local(8, 10),
        row('irgendwann', local(8, 10, 15), false),
        row(local(8, 10), local(8, 11), true),
        turning,
      ),
    ).toBeNull();
  });

  it('keeps a copy across midnight on the day of the meeting it pairs with', () => {
    // A meeting at 23:45 made all-day; its copy at 00:15 is half an hour
    // later, the same appointment, and goes to the meeting's day, not the
    // next one its own date names. And the other way round.
    const at = (day: number, hour: number, minute: number) =>
      new Date(2026, 7, day, hour, minute).toISOString();
    expect(
      futureCarryRow(
        row(at(11, 0, 15), at(11, 1, 15), false),
        at(11, 0, 15),
        row(at(10, 23, 45), at(11, 0, 45), false),
        row(local(8, 10), local(8, 11), true),
        turning,
      ),
    ).toMatchObject({ all_day: true, start: local(8, 10), end: local(8, 11) });
    expect(
      futureCarryRow(
        row(at(10, 23, 45), at(11, 0, 45), false),
        at(10, 23, 45),
        row(at(11, 0, 15), at(11, 1, 15), false),
        row(local(8, 11), local(8, 12), true),
        turning,
      ),
    ).toMatchObject({ all_day: true, start: local(8, 11), end: local(8, 12) });
  });

  it('puts a copy cut on an earlier day that many days earlier', () => {
    // An all-day series given 14:00 from Monday; the copy's own cut is the
    // Sunday before: Sunday at 14:00.
    expect(
      futureCarryRow(
        row(local(8, 9, 13), local(8, 9, 14), false),
        local(8, 9, 13),
        row(local(8, 10), local(8, 11), true),
        row(local(8, 10, 14), local(8, 10, 15), false),
        turning,
      ),
    ).toMatchObject({ all_day: false, start: local(8, 9, 14), end: local(8, 9, 15) });
  });

  it('gives a copy as many days as the series has, across summer time', () => {
    // A meeting made three days long; a week later, past the end of summer
    // time in Berlin, its copy is three days long from its own Monday.
    expect(
      futureCarryRow(
        row(local(10, 26, 14), local(10, 26, 15), false),
        local(10, 26, 14),
        row(local(10, 19, 14), local(10, 19, 15), false),
        row(local(10, 19), local(10, 22), true),
        turning,
      ),
    ).toMatchObject({ all_day: true, start: local(10, 26), end: local(10, 29) });
  });

  it("reads the series' new day by its nearest midnight", () => {
    // Stored three hours before the device's midnight, as a calendar a zone
    // away stores a day: still Monday, so a week on is the next Monday.
    const before = (iso: string) => new Date(Date.parse(iso) - 3 * 60 * 60 * 1000).toISOString();
    expect(
      futureCarryRow(
        row(local(8, 17, 14), local(8, 17, 15), false),
        local(8, 17, 14),
        row(local(8, 10, 14), local(8, 10, 15), false),
        row(before(local(8, 10)), before(local(8, 11)), true),
        turning,
      ),
    ).toMatchObject({ all_day: true, start: local(8, 17), end: local(8, 18) });
  });

  it("keeps the new hour on the series' own clock where only the device changes", () => {
    // An all-day series given 10:00 in Tokyo, which keeps no summer time; the
    // copy's cut two weeks on is past the end of summer time in Berlin and in
    // New York: still 10:00 in Tokyo, not the hour this device showed.
    const tokyo = { tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' };
    expect(
      futureCarryRow(
        row(local(11, 2), local(11, 3), true),
        local(11, 2),
        row(local(10, 19), local(10, 20), true),
        { ...row('2026-10-19T01:00:00.000Z', '2026-10-19T02:00:00.000Z', false), zone: tokyo },
        turning,
      ),
    ).toMatchObject({
      all_day: false,
      start: '2026-11-02T01:00:00.000Z',
      end: '2026-11-02T02:00:00.000Z',
    });
  });
});

describe('onDayNamedBy, a copy of the other kind onto the day the occurrence names (3.8b)', () => {
  it("keeps a copy's hour on its own zone's clock", () => {
    // A copy at 09:00 in New York put on a day past the end of summer time
    // in Berlin, before New York's: 09:00 there still.
    const ny = { tzid: 'America/New_York', end_tzid: 'America/New_York' };
    const by = { start: new Date(2026, 9, 30).toISOString(), all_day: true };
    const copy = {
      start: '2026-10-19T13:00:00.000Z',
      end: '2026-10-19T14:00:00.000Z',
      all_day: false,
      zone: ny,
    };
    const placed = onDayNamedBy(copy, by);
    // 09:00 in New York on the date that is the device's 30 October.
    expect(placed).not.toBeNull();
    const start = new Date(placed!.start);
    const newYork = new Intl.DateTimeFormat('en-GB', {
      timeZone: 'America/New_York',
      hour: '2-digit',
      minute: '2-digit',
    });
    expect(newYork.format(start)).toBe('09:00');
    expect(start.getDate()).toBe(30);
    expect(Date.parse(placed!.end) - start.getTime()).toBe(60 * 60 * 1000);
  });
});
