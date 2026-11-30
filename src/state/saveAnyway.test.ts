import { describe, expect, it } from 'vitest';
import { remindersNotArriving, saveAnywayQuestion } from '@aperio/shared';

import i18n from '../i18n';

const de = i18n.getFixedT('de') as unknown as (key: string, vars?: Record<string, unknown>) => string;

// What a calendar cannot store, asked once before the save (Toni, 2026-11-30:
// "Erinnerung kommt nicht an", "Serie auf UTC").
describe('remindersNotArriving', () => {
  const after = { kind: { type: 'relative' as const, minutes_before: -10 } };
  const before = { kind: { type: 'relative' as const, minutes_before: 15 } };
  const fromEnd = { kind: { type: 'relative_to_end' as const, minutes_before: 5 } };

  it('counts what the calendar does not keep, and nothing it keeps', () => {
    expect(
      remindersNotArriving([after, before, fromEnd, after], { afterStart: false, beforeEnd: false }),
    ).toEqual({ afterStart: 2, fromEnd: 1 });
    expect(
      remindersNotArriving([after, fromEnd], { afterStart: true, beforeEnd: true }),
    ).toEqual({ afterStart: 0, fromEnd: 0 });
  });
});

describe('saveAnywayQuestion', () => {
  it('asks nothing where nothing is lost', () => {
    expect(
      saveAnywayQuestion(
        { calendar: 'Arbeit', utcClock: null, lost: { afterStart: 0, fromEnd: 0 }, placement: true },
        de,
      ),
    ).toBeNull();
  });

  it('asks one question for the zone and the reminders together', () => {
    const q = saveAnywayQuestion(
      {
        calendar: 'Arbeit',
        utcClock: 'Europe/Berlin',
        lost: { afterStart: 2, fromEnd: 1 },
        placement: true,
      },
      de,
    );
    expect(q?.title).toBe('Trotzdem speichern?');
    expect(q?.zone).toBe(true);
    expect(q?.message).toBe(
      '„Arbeit“ kann die Zeitzone Berlin nicht speichern: Die Serie steht dann auf UTC, ihre Zeiten gelten in UTC und verrutschen bei der Zeitumstellung. ' +
        '2 Erinnerungen nach Beginn kämen in „Arbeit“ nicht an: Der Kalender speichert keine. ' +
        'Eine Erinnerung ab dem Ende käme in „Arbeit“ nicht an: Der Kalender zählt nur ab dem Beginn. ' +
        'Mit „Nur in Aperio“ blieben sie erhalten. Trotzdem so speichern?',
    );
  });

  it('offers "Nur in Aperio" only where the editor has it', () => {
    const q = saveAnywayQuestion(
      { calendar: 'Arbeit', utcClock: null, lost: { afterStart: 1, fromEnd: 0 }, placement: false },
      de,
    );
    expect(q?.zone).toBe(false);
    expect(q?.message).not.toMatch(/Nur in Aperio/);
  });
});
