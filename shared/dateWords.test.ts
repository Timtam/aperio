import { describe, expect, it } from 'vitest';

import { dateWords } from './index';

// A Wednesday, in the device's own zone, whichever that is.
const at = new Date(2026, 11, 30, 14, 5);

describe('dateWords', () => {
  it('writes a date in German', () => {
    const words = dateWords('de');
    expect(words.fullDay(at)).toBe('Mittwoch, 30. Dezember 2026');
    expect(words.longDay(at)).toBe('30. Dezember 2026');
    expect(words.shortDay(at)).toBe('30.12.2026');
    expect(words.clock(at)).toBe('14:05');
    expect(words.dayAndTime(at)).toBe('30. Dezember 2026 um 14:05');
    expect(words.month(at)).toBe('Dezember 2026');
    expect(words.monthName(at)).toBe('Dezember');
    expect(words.weekday(at)).toBe('Mittwoch');
  });

  it('writes a date in English', () => {
    const words = dateWords('en');
    expect(words.fullDay(at)).toBe('Wednesday, December 30, 2026');
    expect(words.shortDay(at)).toBe('12/30/2026');
    expect(words.clock(at)).toMatch(/^2:05\sPM$/);
  });

  // What the device's clock shows, on either side of a change of the clocks and of midnight.
  it.each([
    [new Date(2026, 0, 1), '1. Januar 2026', '00:00'],
    [new Date(2026, 6, 1, 23, 59), '1. Juli 2026', '23:59'],
  ])('names the day and the time of the device for %s', (date, day, clock) => {
    const words = dateWords('de');
    expect(words.longDay(date)).toBe(day);
    expect(words.clock(date)).toBe(clock);
  });

  it('refuses a date that is none', () => {
    expect(() => dateWords('de').fullDay(new Date('nonsense'))).toThrow(RangeError);
  });

  it('is the same object for a language, so a view can compare it', () => {
    expect(dateWords('de')).toBe(dateWords('de'));
  });
});
