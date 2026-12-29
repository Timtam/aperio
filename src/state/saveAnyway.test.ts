import { describe, expect, it } from 'vitest';
import {
  type AnewLoss,
  defaultsQuestion,
  eventMoveQuestion,
  savedMoveQuestion,
  NOTHING_LOST,
  oneQuestion,
  remindersLostIn,
  remindersNotArriving,
  type ReminderKind,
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
describe('eventMoveQuestion and remindersQuestion', () => {
  const after = { kind: { type: 'relative' as const, minutes_before: -10 } };
  const google = { name: 'Google', reminder_capabilities: { after_start: false, before_end: false } };
  const icloud = { name: 'iCloud', reminder_capabilities: { after_start: true, before_end: true } };
  const lossless = { source: null, invitation: null };
  const written = (rows: { kind: ReminderKind }[], ...changed: { kind: ReminderKind }[][]) => ({
    row: { reminders: rows },
    changed: changed.map((reminders) => ({ reminders })),
    loss: NOTHING_LOST,
  });

  it('asks a move into a calendar that does not keep a reminder, as a move', () => {
    expect(
      eventMoveQuestion({ ...lossless, target: google, prepared: written([after]), mode: 'move' }, de),
    ).toEqual({
      title: 'Trotzdem verschieben?',
      message:
        'Eine Erinnerung nach Beginn käme in „Google“ nicht an: Der Kalender speichert keine. Trotzdem so verschieben?',
      confirm: 'Trotzdem verschieben',
      destructive: false,
    });
    expect(
      eventMoveQuestion({ ...lossless, target: google, prepared: written([after]), mode: 'copy' }, de)
        ?.title,
    ).toBe('Trotzdem kopieren?');
  });

  it('counts those of the changed occurrences the series brings', () => {
    const prepared = written([], [after], [after]);
    expect(eventMoveQuestion({ ...lossless, target: google, prepared, mode: 'copy' }, de)?.message).toMatch(
      /^2 Erinnerungen nach Beginn kämen in „Google“ nicht an/,
    );
  });

  it('asks nothing where the target keeps them, and nothing without reminders', () => {
    expect(
      eventMoveQuestion({ ...lossless, target: icloud, prepared: written([after]), mode: 'move' }, de),
    ).toBeNull();
    expect(
      eventMoveQuestion({ ...lossless, target: google, prepared: written([]), mode: 'move' }, de),
    ).toBeNull();
    // A duplicate stays in its calendar, which keeps them as it did.
    expect(
      eventMoveQuestion({ ...lossless, target: google, prepared: written([after]), mode: 'duplicate' }, de),
    ).toBeNull();
  });

  it("folds the reminders into the invitation question, reasons first, under the invitation's title", () => {
    const q = eventMoveQuestion(
      {
        target: google,
        source: null,
        prepared: written([after]),
        mode: 'move',
        invitation: [
          { key: 'dialogs.moveCopy.invitationMoveQuestion', slots: { title: 'Quartalsrunde' } },
        ],
      },
      de,
    );
    expect(q?.destructive).toBe(true);
    expect(q?.title).toBe('Einladung verschieben?');
    expect(q?.confirm).toBe('Verschieben');
    expect(q?.message).toMatch(
      /^Eine Erinnerung nach Beginn käme in „Google“ nicht an: Der Kalender speichert keine\. „Quartalsrunde“ organisiert jemand anderes\. .*Trotzdem verschieben\?$/,
    );
  });

  it('sums the rows of an import list, as an import', () => {
    expect(
      remindersQuestion(
        {
          calendar: google,
          appointments: [{ reminders: [after] }, { reminders: [after] }, { reminders: [] }],
          action: 'import',
        },
        de,
      )?.message,
    ).toBe(
      '2 Erinnerungen nach Beginn kämen in „Google“ nicht an: Der Kalender speichert keine. Trotzdem so importieren?',
    );
  });
});

// An appointment written anew does not carry everything the old one had, and
// that is asked before anything is written (Toni, 2026-12-22).
describe('what a new appointment loses of the old one', () => {
  const privat = { name: 'Privat', reminder_capabilities: { after_start: true, before_end: true } };
  const iCloud = { notifier_name: 'iCloud' };
  const lost = (loss: Partial<AnewLoss>): AnewLoss => ({ ...NOTHING_LOST, ...loss });
  const ask = (loss: Partial<AnewLoss>, mode: 'move' | 'copy' | 'duplicate', source: object | null = null) =>
    eventMoveQuestion(
      {
        target: privat,
        source,
        prepared: { row: { reminders: [] }, changed: [], loss: lost(loss) },
        mode,
        invitation: null,
      },
      de,
    );

  it('counts the changed occurrences, and says where they stand afterwards', () => {
    expect(ask({ series: true, changed: 1 }, 'move')).toEqual({
      title: 'Trotzdem verschieben?',
      message:
        'Ein einzeln geänderter Termin steht in „Privat“ wieder zu seiner üblichen Zeit, mit den Angaben der Serie. Trotzdem so verschieben?',
      confirm: 'Trotzdem verschieben',
      // The original goes, and the changes with it.
      destructive: true,
    });
    expect(ask({ series: true, changed: 3 }, 'move')?.message).toMatch(
      /^3 einzeln geänderte Termine stehen in „Privat“ wieder zu ihrer üblichen Zeit/,
    );
    const copy = ask({ series: true, changed: 1 }, 'copy');
    expect(copy).toEqual({
      title: 'Trotzdem kopieren?',
      message:
        'Ein einzeln geänderter Termin steht in der Kopie zu seiner üblichen Zeit, mit den Angaben der Serie. Trotzdem so kopieren?',
      confirm: 'Trotzdem kopieren',
      destructive: false,
    });
    expect(ask({ series: true, changed: 2 }, 'duplicate')).toEqual({
      title: 'Trotzdem duplizieren?',
      message:
        '2 einzeln geänderte Termine stehen in der Kopie zu ihrer üblichen Zeit, mit den Angaben der Serie. Trotzdem so duplizieren?',
      confirm: 'Trotzdem duplizieren',
      destructive: false,
    });
  });

  it('says that a changed occurrence outside the series is missing afterwards', () => {
    expect(ask({ series: true, outside: 1 }, 'move')).toEqual({
      title: 'Trotzdem verschieben?',
      message:
        'Ein einzeln geänderter Termin liegt außerhalb der Serie und kommt nicht mit nach „Privat“. Trotzdem so verschieben?',
      confirm: 'Trotzdem verschieben',
      destructive: true,
    });
    const both = ask({ series: true, changed: 1, outside: 2 }, 'copy');
    expect(both?.message).toMatch(
      /^Ein einzeln geänderter Termin steht in der Kopie .* 2 einzeln geänderte Termine liegen außerhalb der Serie und fehlen in der Kopie\. Trotzdem so kopieren\?$/,
    );
    expect(both?.destructive).toBe(false);
  });

  it('says that a cancelled event or series would stand as if it took place', () => {
    expect(ask({ cancelled: true }, 'move')?.message).toBe(
      'Dieser Termin ist abgesagt. In „Privat“ steht er als normaler Termin, als fände er statt. Trotzdem so verschieben?',
    );
    expect(ask({ cancelled: true, series: true }, 'move')?.message).toMatch(
      /^Diese Serie ist abgesagt\. In „Privat“ steht sie als normale Serie/,
    );
    expect(ask({ cancelled: true }, 'duplicate')?.message).toMatch(
      /^Dieser Termin ist abgesagt\. Die Kopie ist ein normaler Termin/,
    );
    expect(ask({ cancelled: true, series: true }, 'copy')?.message).toMatch(
      /^Diese Serie ist abgesagt\. Die Kopie ist eine normale Serie/,
    );
  });

  it('says that the guests hear of a cancellation and nobody is invited anew', () => {
    const named = ask({ guests: true }, 'move', iCloud);
    expect(named?.message).toBe(
      'iCloud sagt den Teilnehmern ab, und in „Privat“ wird niemand neu eingeladen. Trotzdem so verschieben?',
    );
    expect(named?.destructive).toBe(true);
    expect(ask({ guests: true }, 'move')?.message).toMatch(/^Der Kalenderserver sagt den Teilnehmern ab/);
  });

  it('puts every reason into one question', () => {
    const q = eventMoveQuestion(
      {
        target: { name: 'Privat', reminder_capabilities: { after_start: false, before_end: false } },
        source: iCloud,
        prepared: {
          row: { reminders: [{ kind: { type: 'relative', minutes_before: -10 } }] },
          changed: [],
          loss: lost({ series: true, changed: 2, guests: true }),
        },
        mode: 'move',
        invitation: null,
      },
      de,
    );
    expect(q?.message).toMatch(
      /^2 einzeln geänderte Termine .* iCloud sagt den Teilnehmern ab.* Eine Erinnerung nach Beginn .* Trotzdem so verschieben\?$/,
    );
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
