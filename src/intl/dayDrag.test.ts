import { describe, expect, it } from 'vitest';

import { droppedOnDay } from '../../shared/dayDrag';
import { localDateKey } from '../../shared/dateKey';

/**
 * A drag onto another day (DESIGN-event-time-zone.md, 3.2: E13, K1): a timed
 * event keeps its time of day on its own clock and lands on the dropped day;
 * an all-day one moves by the device's days.
 */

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
