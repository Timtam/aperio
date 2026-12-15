import { describe, expect, it } from 'vitest';

import {
  answeredTail,
  futureCarryFor,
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
  const changed: CarryField[] = ['start_zone', 'title'];
  if (endTzid !== BERLIN) changed.push('end_zone');
  if (later !== 0 || keepWall) changed.push('start');
  if (later !== 0 || keepWall || longer !== 0) changed.push('end');
  return { move, before, after, changed };
}

const at = (iso: string) => Date.parse(iso);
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
    // Nothing reaches it without a text: named, not written.
    expect(ask(['start_zone', 'end_zone'])).toEqual({
      kind: 'none',
      reason: 'nothing',
      verdict: { outcome: 'refused', reason: 'off_pattern' },
    });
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
      zoneMove: move,
      today: TODAY,
    });
    expect(carry).toMatchObject({
      kind: 'whole',
      shiftMinutes: -360,
      row: { id: 'copy-1', recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10' }, tzid: NEW_YORK },
    });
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
        zoneMove: move,
        today: TODAY,
      }),
    ).toEqual({ kind: 'none', reason: 'no_occurrence', verdict: null });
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
    const ask = (calendar: { time_zones?: 'all' | 'none' | string[] }) =>
      futureCarryFor({
        copy: allDay(),
        cutoffIso: '2026-11-16T00:00:00.000Z',
        rows: [],
        calendar,
        before: allDayBefore,
        after: timed,
        changed: turning,
        zoneMove: null,
        today: TODAY,
        device,
      });

    it("takes the series' zones (T10)", () => {
      expect(ask({})).toMatchObject({
        kind: 'split',
        verdict: { outcome: 'changed', tzid: NEW_YORK, end_tzid: NEW_YORK },
        row: { all_day: false, tzid: NEW_YORK, end_tzid: NEW_YORK, title: 'Wochenplanung kurz' },
      });
    });

    it('stays all-day with the texts where its calendar cannot take them (K12)', () => {
      expect(ask({ time_zones: [BERLIN] })).toMatchObject({
        kind: 'split',
        verdict: { outcome: 'refused', reason: 'zone_not_storable' },
        row: { all_day: true, title: 'Wochenplanung kurz' },
      });
    });
  });
});
