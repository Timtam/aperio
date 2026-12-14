import { describe, expect, it } from 'vitest';

import { occurrenceAsAnswered, seriesAsAnswered, type ZoneAnswer } from '@aperio/shared';

/**
 * The series and the occurrence a whole series opened from one of its
 * occurrences is measured against, as the core's answers leave them
 * (DESIGN-event-time-zone.md, 2g-2c; both editors since 2g-3c). Pure: the
 * editors' own tests run them through the core.
 */

/** A weekly series on Berlin's clock, Mondays 10:00 to 11:00. */
const SERIES = {
  id: 'ev-berlin',
  start: '2026-11-02T09:00:00.000Z',
  end: '2026-11-02T10:00:00.000Z',
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: ['2026-11-09T09:00:00.000Z'] },
  tzid: 'Europe/Berlin',
  end_tzid: 'Europe/Berlin',
};

describe('seriesAsAnswered', () => {
  it('is the series as loaded where no clock was chosen for its rule', () => {
    expect(seriesAsAnswered(SERIES, null, null)).toBe(SERIES);
  });

  it('is the series as loaded where it does not repeat', () => {
    const single = { ...SERIES, recurrence: null };
    expect(seriesAsAnswered(single, null, { tzid: 'America/New_York' })).toBe(single);
  });

  it('puts both edges on the clock chosen where no answer moved the series', () => {
    expect(seriesAsAnswered(SERIES, null, { tzid: 'America/New_York' })).toEqual({
      ...SERIES,
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
  });

  it("takes the answer's start, rule and exceptions, and keeps its length", () => {
    const answer: ZoneAnswer = {
      start: '2026-11-02T15:00:00.000Z',
      rrule: 'FREQ=WEEKLY;BYDAY=MO',
      exceptions: ['2026-11-09T15:00:00.000Z'],
      movedMinutes: 360,
    };
    expect(seriesAsAnswered(SERIES, answer, { tzid: 'America/New_York' })).toEqual({
      ...SERIES,
      start: '2026-11-02T15:00:00.000Z',
      end: '2026-11-02T16:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: ['2026-11-09T15:00:00.000Z'] },
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
  });

  it('writes no zone where the clock chosen is none', () => {
    expect(seriesAsAnswered(SERIES, null, { tzid: null })).toMatchObject({ tzid: null, end_tzid: null });
  });
});

describe('occurrenceAsAnswered', () => {
  /** Monday 16 November 2026, 10:00 in Berlin. */
  const OCCURRENCE = { ...SERIES, start: '2026-11-16T09:00:00.000Z', end: '2026-11-16T10:00:00.000Z' };

  it('is the occurrence opened where no answer moved it', () => {
    expect(occurrenceAsAnswered(OCCURRENCE, null)).toBe(OCCURRENCE);
    expect(occurrenceAsAnswered(OCCURRENCE, OCCURRENCE.start)).toBe(OCCURRENCE);
    expect(occurrenceAsAnswered(OCCURRENCE, '2026-11-16T09:00:00Z')).toBe(OCCURRENCE);
  });

  it('stands where the last answer put it, its length kept', () => {
    expect(occurrenceAsAnswered(OCCURRENCE, '2026-11-16T15:00:00.000Z')).toEqual({
      ...OCCURRENCE,
      start: '2026-11-16T15:00:00.000Z',
      end: '2026-11-16T16:00:00.000Z',
    });
  });

  it('is the occurrence opened where the baseline cannot be read', () => {
    expect(occurrenceAsAnswered(OCCURRENCE, 'not a date')).toBe(OCCURRENCE);
  });
});
