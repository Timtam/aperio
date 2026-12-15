import { describe, expect, it } from 'vitest';

import {
  DEFAULT_RECURRENCE_CAPABILITIES,
  applyClockChange,
  calendarZonesOf,
  fieldsAt,
  savedSeries,
  seriesZoneOf,
  occurrenceZonesToSave,
  nextZoneAnswer,
  seriesZoneChanged,
  zoneMoveOf,
} from '@aperio/shared';

/**
 * The series clock form model (stage 10 of DESIGN-series-time-zone.md): the
 * part that stays whoever answers the zones — the zones a calendar stores,
 * what a save writes, what an answer of the core does to the fields, and
 * what a whole-series save moved. Which zones a form shows and a save writes
 * the core answers (DESIGN-event-time-zone.md; src/intl/eventZoneFormHull.test.ts).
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

describe('what a save writes (savedSeries)', () => {
  it('builds the repeat with the exceptions the form holds, and the zones on the event', () => {
    // The zone of the start and of the end (DESIGN-event-time-zone.md, T1).
    const berlin = { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' };
    expect(savedSeries('FREQ=DAILY', ['2026-11-03T08:00:00Z'], berlin)).toEqual({
      recurrence: { rrule: 'FREQ=DAILY', exceptions: ['2026-11-03T08:00:00Z'] },
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    });
    expect(savedSeries('FREQ=DAILY', null, { tzid: null, end_tzid: null })).toEqual({
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
      tzid: null,
      end_tzid: null,
    });
    // An event that does not repeat carries the zones it is given (the core
    // names them, `eventZonesToSave`).
    expect(savedSeries(null, null, { tzid: 'Europe/Berlin', end_tzid: 'America/New_York' })).toEqual({
      recurrence: null,
      tzid: 'Europe/Berlin',
      end_tzid: 'America/New_York',
    });
  });
});

describe('the zones one occurrence keeps (occurrenceZonesToSave, T9, E6)', () => {
  const series = { tzid: 'Europe/Berlin', end_tzid: 'America/New_York' };
  const timed = { allDay: false, openedAllDay: false };

  it("gives an expanded occurrence its series' zones, an exception its own", () => {
    // The expanded row carries the series' zones (`expandEvent`); written in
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

describe('the zone move a whole-series save made (zoneMoveOf, stage 13)', () => {
  const stored = {
    start: '2026-11-22T23:30:00.000Z',
    end: '2026-11-23T00:30:00.000Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=SU,WE' },
    tzid: null as string | null,
  };
  const answer = {
    start: '2026-11-21T23:30:00.000Z',
    rrule: 'FREQ=WEEKLY;BYDAY=SU,WE',
    exceptions: [],
    movedMinutes: -1380,
  };
  const saved = {
    ...stored,
    start: answer.start,
    end: '2026-11-22T00:30:00.000Z',
    recurrence: { rrule: answer.rrule },
    tzid: 'Europe/Berlin',
    end_tzid: 'Europe/Berlin',
  };

  it('is the series before and after, where the answers left its start, and how far', () => {
    expect(zoneMoveOf(stored, saved, answer)).toEqual({
      anchorBefore: { rrule: 'FREQ=WEEKLY;BYDAY=SU,WE', start: stored.start, tzid: null, endTzid: null },
      anchorAfter: {
        rrule: answer.rrule,
        start: answer.start,
        tzid: 'Europe/Berlin',
        endTzid: 'Europe/Berlin',
      },
      appliedStart: answer.start,
      movedMinutes: -1380,
      newLengthMs: null,
    });
  });

  it('carries a new length only where the save changed it', () => {
    const longer = { ...saved, end: '2026-11-22T01:30:00.000Z' };
    expect(zoneMoveOf(stored, longer, answer)?.newLengthMs).toBe(2 * 60 * 60_000);
  });

  it('is none without an answer, or where the zone is the same clock', () => {
    expect(zoneMoveOf(stored, saved, null)).toBeNull();
    // Every UTC name is one clock, and an alias is its zone.
    const utc = { ...saved, recurrence: { ...saved.recurrence }, tzid: 'Etc/UTC' };
    expect(seriesZoneChanged(stored, utc)).toBe(false);
    expect(zoneMoveOf(stored, utc, answer)).toBeNull();
    const calcutta = { ...stored, recurrence: { ...stored.recurrence }, tzid: 'Asia/Calcutta' };
    const kolkata = { ...stored, recurrence: { ...stored.recurrence }, tzid: 'Asia/Kolkata' };
    expect(seriesZoneChanged(calcutta, kolkata)).toBe(false);
  });

  it('is no zone change where the save turned the repeat off or made the series all-day', () => {
    expect(seriesZoneChanged(stored, { ...saved, recurrence: null })).toBe(false);
    expect(seriesZoneChanged(stored, { ...saved, all_day: true })).toBe(false);
    expect(seriesZoneChanged(stored, saved)).toBe(true);
  });
});
