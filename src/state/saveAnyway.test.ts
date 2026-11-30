import { describe, expect, it } from 'vitest';
import { defaultsQuestion, remindersNotArriving, saveAnywayQuestion } from '@aperio/shared';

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
    ).toEqual({ afterStart: 2, fromEnd: 1, beyondFirst: 0 });
    expect(
      remindersNotArriving([after, fromEnd], { afterStart: true, beforeEnd: true }),
    ).toEqual({ afterStart: 0, fromEnd: 0, beyondFirst: 0 });
  });

  it('counts the "minutes before" rows beyond the first where only one is kept', () => {
    expect(
      remindersNotArriving([before, before, before, after], {
        afterStart: false,
        beforeEnd: false,
        oneBeforeStart: true,
      }),
    ).toEqual({ afterStart: 1, fromEnd: 0, beyondFirst: 2 });
    expect(
      remindersNotArriving([before, before], { afterStart: true, beforeEnd: true }).beyondFirst,
    ).toBe(0);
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

describe('defaultsQuestion', () => {
  const before = (attach: boolean) => ({ kind: { type: 'relative' as const, minutes_before: 15 }, attach });
  const after = (attach: boolean) => ({ kind: { type: 'relative' as const, minutes_before: -10 }, attach });
  const kept = { afterStart: false, beforeEnd: false, oneBeforeStart: true };

  it('asks when a change attaches what the calendar does not keep', () => {
    const q = defaultsQuestion(
      { calendar: 'Exchange', prev: [after(false)], next: [after(true)], kept },
      de,
    );
    expect(q?.title).toBe('Erinnerung so anhängen?');
    expect(q?.message).toBe(
      'Eine angehängte Erinnerung nach Beginn käme in neuen Terminen von „Exchange“ nicht an: Der Kalender speichert keine. Trotzdem so einstellen?',
    );
  });

  it('asks before a second "minutes before" default is attached where one is kept', () => {
    const q = defaultsQuestion(
      { calendar: 'Exchange', prev: [before(true), before(false)], next: [before(true), before(true)], kept },
      de,
    );
    expect(q?.message).toMatch(/speichert nur eine Erinnerung vor oder zu Beginn je Termin/);
  });

  it('asks nothing for a change that loses nothing new, or a row that stays in Aperio', () => {
    expect(
      defaultsQuestion({ calendar: 'Exchange', prev: [after(true)], next: [after(true), before(true)], kept }, de),
    ).toBeNull();
    expect(
      defaultsQuestion({ calendar: 'Exchange', prev: [], next: [after(false)], kept }, de),
    ).toBeNull();
  });
});
