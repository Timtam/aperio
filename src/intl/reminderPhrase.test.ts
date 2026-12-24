import { describe, expect, it } from 'vitest';

import { reminderPhrase } from '@aperio/shared';
import i18n from '../i18n';

/**
 * A reminder in words, for the rows a calendar Aperio cannot write to brought
 * with an appointment: shown to read, one sentence each (Toni, 2026-11-29).
 */

const de = i18n.getFixedT('de') as unknown as (key: string, vars?: Record<string, unknown>) => string;
const en = i18n.getFixedT('en') as unknown as (key: string, vars?: Record<string, unknown>) => string;
const timed = (t: typeof de, language: string) => ({
  mode: 'event' as const,
  allDay: false,
  t,
  language,
});

describe('reminderPhrase', () => {
  it('counts a task\'s from when it is due', () => {
    const say = (minutes_before: number) =>
      reminderPhrase({ type: 'relative', minutes_before }, { ...timed(de, 'de'), mode: 'task' });
    expect(say(15)).toBe('15 Minuten vor Fälligkeit');
    expect(say(0)).toBe('Bei Fälligkeit');
    expect(say(-15)).toBe('15 Minuten nach Fälligkeit');
  });

  it('counts from the start in the largest whole unit', () => {
    const say = (minutes_before: number) =>
      reminderPhrase({ type: 'relative', minutes_before }, timed(de, 'de'));
    expect(say(15)).toBe('15 Minuten vor Beginn');
    expect(say(1)).toBe('1 Minute vor Beginn');
    expect(say(120)).toBe('2 Stunden vor Beginn');
    expect(say(1440)).toBe('1 Tag vor Beginn');
    expect(say(0)).toBe('Zu Beginn');
    expect(say(-30)).toBe('30 Minuten nach Beginn');
    expect(reminderPhrase({ type: 'relative', minutes_before: 60 }, timed(en, 'en'))).toBe(
      '1 hour before the start',
    );
  });

  it('counts from the end', () => {
    const say = (minutes_before: number) =>
      reminderPhrase({ type: 'relative_to_end', minutes_before }, timed(de, 'de'));
    expect(say(10)).toBe('10 Minuten vor dem Ende');
    expect(say(0)).toBe('Zum Ende');
    expect(say(-60)).toBe('1 Stunde nach dem Ende');
  });

  it("reads an all-day appointment's row as a day and a time", () => {
    const say = (minutes_before: number) =>
      reminderPhrase({ type: 'relative', minutes_before }, { ...timed(de, 'de'), allDay: true });
    expect(say(0)).toBe('Am Tag selbst, zur Tagesstart-Uhrzeit');
    expect(say(1440)).toBe('1 Tag vorher, zur Tagesstart-Uhrzeit');
    // The day before at 18:00: six hours before midnight.
    expect(say(360)).toBe('1 Tag vorher, um 18:00');
    // The day itself at 09:00.
    expect(say(-540)).toBe('Am Tag selbst, um 09:00');
  });

  it('names a fixed time and the next app start', () => {
    expect(
      reminderPhrase({ type: 'absolute', at: '2026-12-01T08:30:00.000Z' }, timed(en, 'en')),
    ).toMatch(/^On December 1, 2026/);
    expect(reminderPhrase({ type: 'app_start' }, timed(de, 'de'))).toBe(
      'Beim nächsten App-Start nach Fälligkeit',
    );
  });
});
