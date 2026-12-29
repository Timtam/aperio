import { describe, expect, it } from 'vitest';
import { defaultsQuestion, remindersNotArriving, remindersQuestion } from '@aperio/shared';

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

// Moving, copying and importing write an appointment's reminders as they
// are: what the target does not keep is asked first, in the action's own
// words (review round 5; Toni: "gleich mit ins Paket").
describe('remindersQuestion', () => {
  const after = { kind: { type: 'relative' as const, minutes_before: -10 } };
  const google = { name: 'Google', reminder_capabilities: { after_start: false, before_end: false } };
  const ask = (...reminders: (typeof after)[][]) =>
    remindersQuestion(
      { calendar: google, appointments: reminders.map((rows) => ({ reminders: rows })) },
      de,
    );

  it('sums the rows of an import list, as an import', () => {
    expect(ask([after], [after], [])).toMatchObject({
      title: 'Trotzdem importieren?',
      message:
        '2 Erinnerungen nach Beginn kämen in „Google“ nicht an: Der Kalender speichert keine. Trotzdem so importieren?',
    });
    expect(ask([])).toBeNull();
  });
});
