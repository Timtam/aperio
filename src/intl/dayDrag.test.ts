import { describe, expect, it } from 'vitest';

import { dragClock, droppedOnDay, landingOnDay, shiftedOnClock } from '../../shared/dayDrag';
import { localDateKey } from '../../shared/dateKey';

/**
 * A drag onto another day (DESIGN-event-time-zone.md, 3.2: E13, K1): a timed
 * event keeps its time of day on its own clock and lands on the dropped day;
 * an all-day one moves by the device's days.
 */

const NEW_YORK = { kind: 'zone', tzid: 'America/New_York' } as const;
const DAY = 86_400_000;

/** The first day of 2026 the device's clock changes on, and whether its
 *  clock then shows a later time (spring); `null` on a clock that never
 *  changes (UTC on CI), or changes by another than a whole hour or before
 *  midnight. */
function deviceChange(): { day: Date; later: boolean } | null {
  for (let d = 2; d <= 365; d++) {
    const noon = new Date(2026, 0, d, 12).getTimezoneOffset();
    const before = new Date(2026, 0, d - 1, 12).getTimezoneOffset();
    if (noon === before) continue;
    // The cases near midnight need a whole hour, changed after the day
    // before has ended: Lord Howe's half hour moves 00:30 only to midnight,
    // and Greenland's change at 23:00 skips 23:30.
    const lastMinute = new Date(2026, 0, d - 1, 23, 59).getTimezoneOffset();
    if (Math.abs(noon - before) !== 60 || lastMinute !== before) return null;
    return { day: new Date(2026, 0, d), later: noon < before };
  }
  return null;
}

/** The device's day `days` after `date`'s. */
const dayAfter = (date: Date, days: number) =>
  localDateKey(new Date(date.getFullYear(), date.getMonth(), date.getDate() + days));

describe('shiftedOnClock', () => {
  it('keeps the time of day on the zone across its own clock change', () => {
    // Saturday 10:00 in New York, the day before it changes to summer time.
    expect(shiftedOnClock('2026-03-07T15:00:00.000Z', 1, NEW_YORK)).toBe('2026-03-08T14:00:00.000Z');
    // And back to winter time.
    expect(shiftedOnClock('2026-10-31T14:00:00.000Z', 1, NEW_YORK)).toBe('2026-11-01T15:00:00.000Z');
  });

  it('reads a time the zone skips on the new day forward', () => {
    // 02:30 is not shown in New York on 8 March 2026: 03:30 summer time.
    expect(shiftedOnClock('2026-03-07T07:30:00.000Z', 1, NEW_YORK)).toBe('2026-03-08T07:30:00.000Z');
  });

  it('takes the earlier of a time the zone shows twice', () => {
    // 01:30 on 1 November 2026 in New York: summer time first.
    expect(shiftedOnClock('2026-10-31T05:30:00.000Z', 1, NEW_YORK)).toBe('2026-11-01T05:30:00.000Z');
  });

  it('carries the seconds the wall time does not name', () => {
    expect(shiftedOnClock('2026-03-07T15:00:30.250Z', 1, NEW_YORK)).toBe('2026-03-08T14:00:30.250Z');
  });

  it("moves on the device's days on its clock", () => {
    const start = new Date(2026, 5, 10, 9, 15).toISOString();
    expect(shiftedOnClock(start, 2, { kind: 'device' })).toBe(new Date(2026, 5, 12, 9, 15).toISOString());
  });

  it('answers the instant itself for no days, and nothing for no instant', () => {
    expect(shiftedOnClock('2026-03-07T15:00:00Z', 0, NEW_YORK)).toBe('2026-03-07T15:00:00.000Z');
    expect(shiftedOnClock('not a time', 1, NEW_YORK)).toBeNull();
  });
});

describe('dragClock', () => {
  it("moves a start with a zone on that zone's clock", () => {
    expect(dragClock({ tzid: 'America/New_York' })).toEqual(NEW_YORK);
  });

  it.each([null, undefined, 'UTC', 'Etc/UTC', 'Mars/Olympus'])(
    "moves a start on %s on the device's clock (E10)",
    (tzid) => {
      expect(dragClock({ tzid })).toEqual({ kind: 'device' });
    },
  );

  it("moves an all-day event on the device's clock whatever it stores (48a)", () => {
    expect(dragClock({ all_day: true, tzid: 'America/New_York' })).toEqual({ kind: 'device' });
  });
});

describe('landingOnDay', () => {
  // Shifts made of the device's own times, so they hold in every device zone.
  const at = (day: number, hour: number, minute: number) => new Date(2026, 5, day, hour, minute).toISOString();

  it("takes the dropped day's count where it lands there", () => {
    expect(landingOnDay(at(10, 23, 30), '2026-06-12', (days) => at(10 + days, 23, 30))).toEqual({
      days: 2,
      at: at(12, 23, 30),
    });
  });

  it('takes a day fewer where the count lands a day late on the device', () => {
    // An hour later on the device after the move: 23:30 shows 00:30.
    expect(landingOnDay(at(10, 23, 30), '2026-06-12', (days) => at(11 + days, 0, 30))).toEqual({
      days: 1,
      at: at(12, 0, 30),
    });
  });

  it('takes a day more where the count lands a day early on the device', () => {
    expect(landingOnDay(at(10, 0, 30), '2026-06-12', (days) => at(9 + days, 23, 30))).toEqual({
      days: 3,
      at: at(12, 23, 30),
    });
  });

  it("keeps the dropped day's count where no count lands there", () => {
    const shifted = (days: number) => (days === 2 ? at(13, 0, 30) : at(10 + days, 23, 30));
    expect(landingOnDay(at(10, 23, 30), '2026-06-12', shifted)).toEqual({ days: 2, at: at(13, 0, 30) });
  });

  it('answers nothing for a start that names no instant or a shift that fails', () => {
    expect(landingOnDay('soon', '2026-06-12', () => at(12, 9, 0))).toBeNull();
    expect(landingOnDay(at(10, 9, 0), '2026-06-12', () => null)).toBeNull();
  });
});

describe('droppedOnDay', () => {
  it('keeps the time of day on its zone and lands on the dropped day', () => {
    // Saturday 12:00 in New York, dragged one day on, across New York's change
    // to summer time: still 12:00 there, whatever the device's zone.
    const event = {
      start: '2026-03-07T17:00:00.000Z',
      end: '2026-03-07T18:00:00.000Z',
      tzid: 'America/New_York',
    };
    const target = dayAfter(new Date(event.start), 1);
    const moved = droppedOnDay(event, target);
    expect(moved).toEqual({ start: '2026-03-08T16:00:00.000Z', end: '2026-03-08T17:00:00.000Z' });
    expect(localDateKey(new Date(moved!.start))).toBe(target);
  });

  it('keeps the time that passes to the end, not the end on its own clock (102a)', () => {
    // Berlin 10:00 to New York 13:00; a day on, New York is in summer time,
    // so the nine hours end at 14:00 there.
    const event = {
      start: '2026-03-07T09:00:00.000Z',
      end: '2026-03-07T18:00:00.000Z',
      tzid: 'Europe/Berlin',
      end_tzid: 'America/New_York',
    };
    expect(droppedOnDay(event, dayAfter(new Date(event.start), 1))).toEqual({
      start: '2026-03-08T09:00:00.000Z',
      end: '2026-03-08T18:00:00.000Z',
    });
  });

  it('reads a time its zone skips on the new day forward', () => {
    // 02:30 in New York on 7 March; on 8 March it reads as 03:30.
    const event = { start: '2026-03-07T07:30:00.000Z', end: '2026-03-07T08:00:00.000Z', tzid: 'America/New_York' };
    expect(droppedOnDay(event, dayAfter(new Date(event.start), 1))?.start).toBe('2026-03-08T07:30:00.000Z');
  });

  it("keeps the device's time of day without a zone (E10)", () => {
    const event = {
      start: new Date(2026, 5, 10, 9, 15).toISOString(),
      end: new Date(2026, 5, 10, 10, 0).toISOString(),
      tzid: 'UTC',
    };
    expect(droppedOnDay(event, '2026-06-13')).toEqual({
      start: new Date(2026, 5, 13, 9, 15).toISOString(),
      end: new Date(2026, 5, 13, 10, 0).toISOString(),
    });
  });

  it("moves an all-day event by the device's days at both edges (48a)", () => {
    const event = {
      start: new Date(2026, 5, 10).toISOString(),
      end: new Date(2026, 5, 11).toISOString(),
      all_day: true,
      tzid: 'America/New_York',
    };
    expect(droppedOnDay(event, '2026-06-13')).toEqual({
      start: new Date(2026, 5, 13).toISOString(),
      end: new Date(2026, 5, 14).toISOString(),
    });
  });

  it('answers nothing for an edge that names no instant', () => {
    expect(droppedOnDay({ start: '2026-06-10T09:00:00Z', end: 'later' }, '2026-06-13')).toBeNull();
  });

  const change = deviceChange();
  it.skipIf(change === null)(
    "counts the days so it lands on the dropped day in the week the device's clock changes (K1)",
    () => {
      // Tokyo never changes its clock, so on the device its time moves by the
      // hour the device changes by. Near midnight that is another day; the
      // count is chosen so the event still lands on the day it was dropped on.
      const { day, later } = change!;
      const before = new Date(day.getFullYear(), day.getMonth(), day.getDate() - 1, later ? 23 : 0, 30);
      const event = {
        start: before.toISOString(),
        end: new Date(before.getTime() + 30 * 60_000).toISOString(),
        tzid: 'Asia/Tokyo',
      };
      const target = dayAfter(before, 2);
      const days = later ? 1 : 3;
      const moved = droppedOnDay(event, target);
      expect(moved?.start).toBe(new Date(before.getTime() + days * DAY).toISOString());
      expect(localDateKey(new Date(moved!.start))).toBe(target);
    },
  );
});
