import { describe, expect, it } from 'vitest';

import type { CalendarEvent } from '../api/types';
import { windowOf } from '@aperio/shared/testing/calendarWindow';
import { buildAllDayBars } from './allDayBars';

/** An all-day boundary as Aperio keeps it: the device's local midnight of
 *  `key`, written in UTC. A UTC midnight is the evening before west of UTC,
 *  where these cases read a day early. */
function day(key: string): string {
  const [y, m, d] = key.split('-').map(Number);
  return new Date(y, m - 1, d).toISOString();
}

function weekStartingMonday(year: number, month: number, day: number): Date[] {
  const out: Date[] = [];
  for (let i = 0; i < 7; i++) {
    out.push(new Date(year, month, day + i));
  }
  return out;
}

function mkEvent(over: Partial<CalendarEvent>): CalendarEvent {
  return {
    id: 'e1',
    calendar_id: 'cal',
    title: 'Urlaub',
    description: null,
    location: null,
    start: day('2026-05-20'),
    end: day('2026-06-03'),
    all_day: true,
    recurrence: null,
    tzid: null,
    end_tzid: null,
    color_label: null,
    reminders: [],
    sound: null,
    attendees: [],
    created_at: '2026-04-01T10:00:00Z',
    updated_at: '2026-04-01T10:00:00Z',
    etag: null,
    ...over,
  };
}

/** The bars of the all-day `events` over `days`. */
function barsOver(events: CalendarEvent[], days: Date[]) {
  return buildAllDayBars(
    windowOf(events).shown.map((one) => ({ event: events[one.event], days: one.days })),
    days,
  );
}

describe('the bars over a week', () => {
  // Mon 2026-05-18 .. Sun 2026-05-24.
  const week = weekStartingMonday(2026, 4, 18);

  it('leaves out what covers none of its days', () => {
    const before = mkEvent({ start: day('2026-05-15'), end: day('2026-05-18') });
    const after = mkEvent({ start: day('2026-05-25'), end: day('2026-05-26') });
    expect(barsOver([before, after], week)).toEqual([]);
  });

  it('spans a single-day all-day event over one column', () => {
    const ev = mkEvent({
      start: day('2026-05-20'),
      end: day('2026-05-21'),
    });
    const bars = barsOver([ev], week);
    expect(bars).toHaveLength(1);
    expect(bars[0].startCol).toBe(3); // Wed
    expect(bars[0].endCol).toBe(3);
    expect(bars[0].lane).toBe(0);
    expect(bars[0].continuesBefore).toBe(false);
    expect(bars[0].continuesAfter).toBe(false);
  });

  it('clips a vacation that runs past both window edges', () => {
    // 2026-05-18 sits in column 1 (Mon); the vacation began before the
    // visible week and runs into the next one.
    const ev = mkEvent({
      start: day('2026-05-15'),
      end: day('2026-05-30'),
    });
    const bars = barsOver([ev], week);
    expect(bars).toHaveLength(1);
    expect(bars[0].startCol).toBe(1);
    expect(bars[0].endCol).toBe(7);
    expect(bars[0].continuesBefore).toBe(true);
    expect(bars[0].continuesAfter).toBe(true);
  });

  it('packs three overlapping all-day events into three lanes', () => {
    const a = mkEvent({
      id: 'a',
      start: day('2026-05-18'),
      end: day('2026-05-21'), // Mon–Wed
    });
    const b = mkEvent({
      id: 'b',
      start: day('2026-05-19'),
      end: day('2026-05-22'), // Tue–Thu
    });
    const c = mkEvent({
      id: 'c',
      start: day('2026-05-20'),
      end: day('2026-05-23'), // Wed–Fri
    });
    const bars = barsOver([a, b, c], week);
    expect(bars.map((x) => x.lane).sort()).toEqual([0, 1, 2]);
    // Leftmost (a) gets the bottom lane after the sort.
    const aBar = bars.find((x) => x.event.id === 'a')!;
    expect(aBar.lane).toBe(0);
  });

  it('reuses a lane when the next bar starts after the previous ends', () => {
    const earlyWeek = mkEvent({
      id: 'early',
      start: day('2026-05-18'),
      end: day('2026-05-20'), // Mon–Tue
    });
    const lateWeek = mkEvent({
      id: 'late',
      start: day('2026-05-21'),
      end: day('2026-05-23'), // Thu–Fri
    });
    const bars = barsOver([earlyWeek, lateWeek], week);
    // Both can share lane 0 — they don't overlap.
    expect(bars.every((b) => b.lane === 0)).toBe(true);
  });

  it('returns an empty array for an empty days window', () => {
    expect(barsOver([mkEvent({})], [])).toEqual([]);
  });
});
