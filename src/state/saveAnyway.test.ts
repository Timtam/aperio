import { describe, expect, it } from 'vitest';
import {
  type AnewLoss,
  defaultsQuestion,
  savedMoveQuestion,
  NOTHING_LOST,
  oneQuestion,
  remindersLostIn,
  remindersNotArriving,
  remindersQuestion,
  saveAnywayQuestion,
} from '@aperio/shared';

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

  // A changed occurrence a move brings has no row in the form.
  it('offers it only for the reminders the form has a row for', () => {
    const google = { name: 'Google', reminder_capabilities: { before_end: true } };
    const row = { reminders: [{ kind: { type: 'relative' as const, minutes_before: -10 } }] };
    const ask = (form: (typeof row)[], changed: (typeof row)[]) =>
      saveAnywayQuestion(
        {
          calendar: 'Google',
          utcClock: null,
          lost: remindersLostIn(google, form, changed),
          placement: true,
        },
        de,
      )?.message;
    expect(ask([row], [])).toMatch(/^Eine Erinnerung .* Mit „Nur in Aperio“ bliebe sie erhalten\./);
    expect(ask([], [row])).not.toMatch(/Nur in Aperio/);
    expect(ask([row], [row, row])).toMatch(
      /^3 Erinnerungen .* blieben die der Serie erhalten, die der einzeln geänderten Termine nicht\./,
    );
  });

  // A stored all-day series that gets times: its zone picker waits until the
  // save (138a), so the question says what helps, and "Nein" does not land
  // on a button that cannot be used ("Nach Stufe 3: kleine Reste", R3).
  it('says what helps where the zone cannot be chosen before the save', () => {
    const q = saveAnywayQuestion(
      {
        calendar: 'Arbeit',
        utcClock: 'Europe/Berlin',
        lost: { afterStart: 0, fromEnd: 0 },
        placement: true,
        zoneWaits: true,
      },
      de,
    );
    expect(q?.zone).toBe(false);
    expect(q?.message).toBe(
      '„Arbeit“ kann die Zeitzone Berlin nicht speichern: Die Serie steht dann auf UTC, ihre Zeiten gelten in UTC und verrutschen bei der Zeitumstellung. ' +
        'Eine andere Zeitzone lässt sich unter „Zeitzone Beginn“ erst nach dem Speichern wählen. ' +
        'Soll die Serie nicht auf UTC stehen, schalte „Ganztägig“ wieder ein, wähle einen anderen Kalender und schalte „Ganztägig“ dann aus. ' +
        'Trotzdem so speichern?',
    );
    // Without a zone among the reasons, a waiting picker changes nothing.
    const reminders = saveAnywayQuestion(
      { calendar: 'Arbeit', utcClock: null, lost: { afterStart: 1, fromEnd: 0 }, placement: false, zoneWaits: true },
      de,
    );
    expect(reminders?.message).not.toMatch(/Zeitzone/);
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

// An appointment written anew does not carry everything the old one had, and
// that is asked before anything is written (Toni, 2026-12-22).
describe('what a save loses of the old appointment', () => {
  const lost = (loss: Partial<AnewLoss>): AnewLoss => ({ ...NOTHING_LOST, ...loss });
  const iCloud = { notifier_name: 'iCloud' };
  const ask = (loss: Partial<AnewLoss>, source: object | null = null) =>
    savedMoveQuestion({ loss: lost(loss), split: false }, { calendar: 'Privat', source }, de)
      ?.message;

  it('says where a changed occurrence stands afterwards, or that it is missing', () => {
    expect(ask({ series: true, changed: 3 })).toMatch(
      /^3 einzeln geänderte Termine stehen in „Privat“ wieder zu ihrer üblichen Zeit/,
    );
    expect(ask({ series: true, outside: 1 })).toBe(
      'Ein einzeln geänderter Termin liegt außerhalb der Serie und kommt nicht mit nach „Privat“. Trotzdem so speichern?',
    );
  });

  it('says that a cancelled event or series would stand as if it took place', () => {
    expect(ask({ cancelled: true })).toBe(
      'Dieser Termin ist abgesagt. In „Privat“ steht er als normaler Termin, als fände er statt. Trotzdem so speichern?',
    );
    expect(ask({ cancelled: true, series: true })).toMatch(
      /^Diese Serie ist abgesagt\. In „Privat“ steht sie als normale Serie/,
    );
  });

  it('says that the guests hear of a cancellation and nobody is invited anew', () => {
    expect(ask({ guests: true }, iCloud)).toBe(
      'iCloud sagt den Teilnehmern ab, und in „Privat“ wird niemand neu eingeladen. Trotzdem so speichern?',
    );
    expect(ask({ guests: true })).toMatch(/^Der Kalenderserver sagt den Teilnehmern ab/);
  });

  it('speaks of the new part where a save cuts the series', () => {
    const into = { calendar: 'Privat', source: iCloud };
    const loss = lost({ series: true, changed: 2, outside: 1 });
    expect(savedMoveQuestion({ loss, split: true }, into, de)?.message).toBe(
      '2 einzeln geänderte Termine stehen im neuen Teil der Serie wieder zu ihrer üblichen Zeit, mit den Angaben der Serie. Ein einzeln geänderter Termin passt nicht zum neuen Teil der Serie und fällt weg. Trotzdem so speichern?',
    );
  });

  it("asks an editor's save in the save's words, together with its other reasons", () => {
    const into = { calendar: 'Privat', source: iCloud };
    const moved = (loss: AnewLoss) => ({ loss, split: false });
    expect(savedMoveQuestion(moved(NOTHING_LOST), into, de)).toBeNull();
    const q = savedMoveQuestion(moved(lost({ series: true, changed: 1 })), into, de);
    expect(q).toMatchObject({
      title: 'Trotzdem speichern?',
      message:
        'Ein einzeln geänderter Termin steht in „Privat“ wieder zu seiner üblichen Zeit, mit den Angaben der Serie. Trotzdem so speichern?',
      confirm: 'Trotzdem speichern',
    });
    const both = oneQuestion(
      q,
      saveAnywayQuestion(
        {
          calendar: 'Privat',
          utcClock: null,
          lost: { afterStart: 1, fromEnd: 0, beyondFirst: 0 },
          placement: false,
          zoneWaits: false,
        },
        de,
      ),
    );
    expect(both?.message).toMatch(
      /^Ein einzeln geänderter Termin .* Eine Erinnerung nach Beginn .* Trotzdem so speichern\?$/,
    );
  });
});
