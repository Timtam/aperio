import { describe, expect, it } from 'vitest';

import {
  dateInput,
  defaultNewEventTimes,
  nextHalfHour,
  timeInput,
  type EventTimes,
} from '@aperio/shared';

const timed = (
  startDate: string,
  startTime: string,
  endDate: string,
  endTime: string,
): EventTimes => ({ startDate, startTime, endDate, endTime, allDay: false });

describe('nextHalfHour', () => {
  it('rounds up to the next :30 within the hour', () => {
    expect(timeInput(nextHalfHour(new Date(2026, 5, 1, 14, 23)))).toBe('14:30');
  });

  it('rolls into the next hour past :30', () => {
    expect(timeInput(nextHalfHour(new Date(2026, 5, 1, 14, 45)))).toBe('15:00');
  });

  it('advances off an exact :00 boundary', () => {
    expect(timeInput(nextHalfHour(new Date(2026, 5, 1, 14, 0)))).toBe('14:30');
  });

  it('advances off an exact :30 boundary into the next hour', () => {
    expect(timeInput(nextHalfHour(new Date(2026, 5, 1, 14, 30)))).toBe('15:00');
  });

  it('zeroes the seconds', () => {
    expect(nextHalfHour(new Date(2026, 5, 1, 14, 23, 47)).getSeconds()).toBe(0);
  });
});

describe('defaultNewEventTimes', () => {
  it('uses the next :00/:30 slot when anchored on today', () => {
    const now = new Date(2026, 5, 1, 14, 23);
    const { start, end } = defaultNewEventTimes('2026-06-01', now);
    expect(dateInput(start)).toBe('2026-06-01');
    expect(timeInput(start)).toBe('14:30');
    expect(timeInput(end)).toBe('15:30');
  });

  it('uses 09:00 when anchored on another day', () => {
    const now = new Date(2026, 5, 1, 14, 23);
    const { start, end } = defaultNewEventTimes('2026-06-05', now);
    expect(dateInput(start)).toBe('2026-06-05');
    expect(timeInput(start)).toBe('09:00');
    expect(timeInput(end)).toBe('10:00');
  });

  it('falls back to the next full hour without an anchor', () => {
    const now = new Date(2026, 5, 1, 14, 23);
    const { start, end } = defaultNewEventTimes(undefined, now);
    expect(dateInput(start)).toBe('2026-06-01');
    expect(timeInput(start)).toBe('15:00');
    expect(timeInput(end)).toBe('16:00');
  });
});
