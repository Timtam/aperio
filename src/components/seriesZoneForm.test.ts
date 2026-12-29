import { describe, expect, it } from 'vitest';

import {
  DEFAULT_RECURRENCE_CAPABILITIES,
  applyClockChange,
  calendarZonesOf,
  fieldsAt,
  seriesZoneOf,
  occurrenceZonesToSave,
  nextZoneAnswer,
} from '@aperio/shared';

/**
 * The series clock form model (stage 10 of DESIGN-series-time-zone.md): the
 * part that stays whoever answers the zones — the zones a calendar stores, and
 * what an answer of the core does to the fields. Which zones a form shows and a
 * save writes the core answers (DESIGN-event-time-zone.md; src/intl/eventZoneFormHull.test.ts).
 */

describe('the zones a calendar stores (calendarZonesOf, T8)', () => {
  it('reads the calendar row itself, every zone where it says nothing', () => {
    expect(calendarZonesOf({ time_zones: ['Europe/Berlin'] })).toEqual(['Europe/Berlin']);
    expect(calendarZonesOf({})).toBe('all');
    expect(calendarZonesOf(null)).toBe('all');
    // The calendar row names its zones itself; a list left in the recurrence
    // capabilities, where the manifest kept it, is not read.
    const exchangeRow = {
      time_zones: ['Europe/Berlin', 'Asia/Kolkata'],
      recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
    };
    expect(calendarZonesOf(exchangeRow)).toEqual(['Europe/Berlin', 'Asia/Kolkata']);
    const oldShape = { recurrence_capabilities: { time_zones: ['Europe/Berlin'] } };
    expect(calendarZonesOf(oldShape as Parameters<typeof calendarZonesOf>[0])).toBe('all');
  });
});

describe('the zone a series repeats on (seriesZoneOf)', () => {
  it('is the zone it stores, and none for an event that does not repeat (T1)', () => {
    const repeat = { rrule: 'FREQ=WEEKLY', exceptions: [] };
    expect(seriesZoneOf({ recurrence: repeat, tzid: 'Europe/Kiev' })).toBe('Europe/Kiev');
    expect(seriesZoneOf({ recurrence: repeat, tzid: null })).toBeNull();
    expect(seriesZoneOf({ recurrence: repeat })).toBeNull();
    expect(seriesZoneOf({ recurrence: null, tzid: 'Europe/Kiev' })).toBeNull();
  });
});

describe('the zones one occurrence keeps (occurrenceZonesToSave, T9, E6)', () => {
  const series = { tzid: 'Europe/Berlin', end_tzid: 'America/New_York' };
  const timed = { allDay: false, openedAllDay: false };

  it("gives an expanded occurrence its series' zones, an exception its own", () => {
    // The expanded row carries the series' zones (`expandAll`); written in
    // place or carved out, the occurrence keeps standing on them.
    expect(occurrenceZonesToSave({ row: series, ...timed })).toEqual(series);
    // An exception that carries no zone (read before its provider carried
    // them, or written so) keeps none: it is not given the series'.
    expect(occurrenceZonesToSave({ row: { tzid: null, end_tzid: null }, ...timed })).toEqual({
      tzid: null,
      end_tzid: null,
    });
    expect(occurrenceZonesToSave({ row: {}, ...timed })).toEqual({ tzid: null, end_tzid: null });
    // Its own end zone stays its own, and a missing end stays missing.
    expect(occurrenceZonesToSave({ row: { tzid: 'Europe/Berlin' }, ...timed })).toEqual({
      tzid: 'Europe/Berlin',
      end_tzid: null,
    });
  });

  it('sends the names as read, never respelled', () => {
    // A link name and a UTC name as a provider spelled them: respelled, they
    // would read as a change of the occurrence's zone.
    expect(
      occurrenceZonesToSave({ row: { tzid: 'Asia/Calcutta', end_tzid: 'Etc/UTC' }, ...timed }),
    ).toEqual({ tzid: 'Asia/Calcutta', end_tzid: 'Etc/UTC' });
  });

  it('gives an occurrence that is all-day now, or was opened all-day, no zone', () => {
    expect(occurrenceZonesToSave({ row: series, allDay: true, openedAllDay: false })).toEqual({
      tzid: null,
      end_tzid: null,
    });
    // Given a time of day, it stands on the device's clock, as a single does.
    expect(occurrenceZonesToSave({ row: series, allDay: false, openedAllDay: true })).toEqual({
      tzid: null,
      end_tzid: null,
    });
  });
});

describe('an answer of the core (applyClockChange)', () => {
  it("moves an end on another clock with the answer's start, shown on the end's clock", () => {
    // 09:00 Berlin to 08:00 New York on Monday 2 November 2026; the answer
    // moves the start a day on, and the end keeps its elapsed time.
    const fields = fieldsAt(
      '2026-11-02T08:00:00Z',
      '2026-11-02T13:00:00Z',
      { kind: 'zone', tzid: 'Europe/Berlin' },
      { kind: 'zone', tzid: 'America/New_York' },
    );
    const applied = applyClockChange(fields, {
      outcome: 'changed',
      rrule: 'FREQ=WEEKLY;BYDAY=TU',
      start: '2026-11-03T08:00:00Z',
      exceptions: [],
      movedMinutes: 0,
    })!;
    expect(applied.fields.startClock).toEqual({ kind: 'zone', tzid: 'Europe/Berlin' });
    expect(applied.fields.endClock).toEqual({ kind: 'zone', tzid: 'America/New_York' });
    expect(applied.fields.start).toMatchObject({ date: '2026-11-03', time: '09:00' });
    expect(applied.fields.end).toEqual({
      date: '2026-11-03',
      time: '08:00',
      at: '2026-11-03T13:00:00.000Z',
    });
  });
});

describe('the zone answers of one session (nextZoneAnswer, 95a)', () => {
  const answer = (start: string, movedMinutes: number) => ({
    outcome: 'changed' as const,
    rrule: `FREQ=WEEKLY;DTSTART=${start}`,
    start,
    exceptions: [start],
    movedMinutes,
  });

  it('takes the first answer as it is', () => {
    expect(nextZoneAnswer(null, answer('2026-11-23T08:00:00Z', -360))).toEqual({
      start: '2026-11-23T08:00:00Z',
      rrule: 'FREQ=WEEKLY;DTSTART=2026-11-23T08:00:00Z',
      exceptions: ['2026-11-23T08:00:00Z'],
      movedMinutes: -360,
    });
  });

  it('sums how far the occurrences moved, and keeps the rest of the latest', () => {
    const first = nextZoneAnswer(null, answer('2026-11-23T08:00:00Z', -360));
    expect(nextZoneAnswer(first, answer('2026-11-22T08:00:00Z', -1380))).toEqual({
      start: '2026-11-22T08:00:00Z',
      rrule: 'FREQ=WEEKLY;DTSTART=2026-11-22T08:00:00Z',
      exceptions: ['2026-11-22T08:00:00Z'],
      movedMinutes: -1740,
    });
  });
});
