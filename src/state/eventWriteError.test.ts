import { describe, expect, it } from 'vitest';

import {
  afterLanded,
  codeOf,
  errorMessageText,
  errorWireText,
  eventWriteErrorMessage,
  eventWriteFailureReason,
  eventWriteLeftover,
  eventWriteRefusal,
  exceptionsLossOf,
  failureOfWrites,
  familyNotAllSentence,
  landedOf,
  metBusyProvider,
  removeOriginalAfterCopy,
  taskLane,
  LEFT_ALONE,
  writeAll,
  writeErrorMessage,
  refusedBesideMayStand,
  writeNeverLanded,
  writeFailureSentence,
  writeErrorOf,
  writeStatusLanded,
  type WriteError,
} from '@aperio/shared';
import outcome from '../../crates/cal-core/tests/fixtures/writeOutcome.json';
import i18n from '../i18n';
import { Facts, androidError, coreError, iosError } from '../testing/coreErrors';

/**
 * What the user hears when a save, a delete or an answer did not happen.
 *
 * A core error crosses the hosts as its object, which the core's own rules
 * read on both surfaces (stage 2-3d); a host's own error as its code and its
 * words. Before refusals crossed as facts, a blind user heard
 * "forbidden: reply-only-invitation: title" read out in English whatever
 * language the app ran in.
 */

const t = (key: string, values?: Record<string, unknown>): string =>
  i18n.getFixedT('de')(key, values as never) as unknown as string;

/** A host's own error as the desktop host hands it over: its code and its
 *  words, never an object. */
const command = (code: string, message: string) => ({ code, message });

describe("a refusal on the phone, behind Expo's wrapper", () => {
  it('is found after the cause marker, on Android and on iOS', () => {
    const refused = Facts.refused('reply-only-invitation', 'title');
    const android = androidError(refused, 'updateEventJson');
    const ios = iosError(refused, 'updateEventJson');
    for (const err of [android, ios]) {
      expect(eventWriteRefusal(err)).toEqual({
        refusal: 'reply-only-invitation',
        key: 'dialogs.event.writeError.replyOnly',
        detail: 'title',
      });
    }
  });

  it("keeps a detail that holds Expo's words, which the object escapes", () => {
    // Expo puts its sentence before the module's message: the cause starts
    // after the last line break Expo wrote, never inside the object.
    const facts = Facts.plain('conflict', "two\nlines \u2192 Caused by: Büro");
    for (const err of [androidError(facts), iosError(facts)]) {
      expect(writeErrorOf(err)).toEqual(facts);
      expect(codeOf(err)).toBe('conflict');
    }
  });

  it('reads words cut in the middle of a character, and never throws on them', () => {
    // A title sliced through an emoji leaves half of it, which the core's
    // JSON reader refuses; the readers run in the catch that says a failure.
    const desktop = { code: 'network', message: 'B\u00fcro \ud83d' };
    expect(errorMessageText(desktop)).toBe('B\u00fcro \ufffd');
    expect(codeOf(desktop)).toBe('network');
    expect(writeNeverLanded(desktop)).toBe(false);
    expect(errorMessageText(new Error('\udc00 B\u00fcro'))).toBe('\ufffd B\u00fcro');
    expect(errorMessageText(new Error('\ud83d\ude00'))).toBe('\ud83d\ude00');
    expect(writeErrorOf(afterLanded(desktop, 'status'))).toEqual(
      Facts.partlySaved('status', Facts.plain('network', 'B\u00fcro \ufffd')),
    );
  });
});

describe('eventWriteErrorMessage', () => {
  it("says a provider's \"unsupported\" in words, with its explanation", () => {
    const err = command('unsupported', 'iCal feed accounts are read-only');
    expect(eventWriteErrorMessage(err, t)).toBe(
      'Der Anbieter unterstützt diese Änderung nicht (iCal feed accounts are read-only). ' +
        'Es wurde nichts geändert.',
    );
    expect(eventWriteFailureReason(err, t)).toBe(
      'der Anbieter unterstützt es nicht (iCal feed accounts are read-only)',
    );
  });

  it('says that an imported appointment is already in the calendar (I4)', () => {
    // CalDAV answers a kept UID that is taken with a conflict, carrying the
    // token; the conflict's own sentence ("changed on the server") is wrong.
    const err = coreError(Facts.refused('uid-taken', 'imported-1@example.test', 'conflict'));
    expect(eventWriteErrorMessage(err, t)).toBe(
      'Dieser Termin steht schon in diesem Kalender. Es wurde nichts angelegt.',
    );
    expect(eventWriteFailureReason(err, t)).toBe('er steht schon in diesem Kalender');
    expect(writeNeverLanded(err)).toBe(true);
  });

  it('says in words that only the organizer may change a meeting', () => {
    const message = eventWriteErrorMessage(
      coreError(Facts.refused('reply-only-invitation', 'title')),
      t,
    );
    expect(message).toBe('Nur der Organisator kann diese Besprechung ändern. Es wurde nichts geändert.');
    expect(message).not.toMatch(/reply-only|forbidden|title/);
  });

  it('names what the server refused, with its own condition', () => {
    expect(eventWriteErrorMessage(coreError(Facts.refused('server-refused', 'need-privileges')), t)).toBe(
      'Der Server hat diese Änderung abgelehnt (need-privileges). Es wurde nichts geändert.',
    );
  });

  it('reads the refusal whatever kind carried it', () => {
    // The unknown identity travels as a network error: the server could not
    // be asked, and the write is worth retrying.
    const message = eventWriteErrorMessage(
      coreError(
        Facts.refused(
          'identity-unknown',
          'the account’s own addresses could not be read',
          'network',
        ),
      ),
      t,
    );
    expect(message).toMatch(/^Aperio konnte die eigenen Adressen/);
    expect(
      eventWriteRefusal(coreError(Facts.refused('identity-unknown', '', 'network')))?.refusal,
    ).toBe('identity-unknown');
  });

  it('has a sentence for a provider that refused without a token', () => {
    expect(eventWriteErrorMessage(command('forbidden', 'Zugriff verweigert'), t)).toBe(
      'Der Anbieter erlaubt diese Änderung nicht (Zugriff verweigert). Es wurde nichts geändert.',
    );
  });

  it('tells a conflict apart from a refusal', () => {
    expect(eventWriteErrorMessage(command('conflict', 'etag mismatch'), t)).toMatch(
      /^Dieser Termin wurde anderswo geändert/,
    );
  });

  it('gives the same sentence for the shapes the phone throws', () => {
    // Android throws an Error with a code on it, iOS one without; the
    // desktop an object.
    const refused = Facts.refused('reply-only-invitation', 'start');
    for (const mobile of [androidError(refused), iosError(refused)]) {
      expect(eventWriteErrorMessage(mobile, t)).toBe(eventWriteErrorMessage(coreError(refused), t));
    }
  });

  it('keeps anything else it is given, without the Error prefix', () => {
    expect(eventWriteErrorMessage(command('io', 'disk full'), t)).toBe('io: disk full');
    expect(eventWriteErrorMessage(new Error('boom'), t)).toBe('boom');
    expect(eventWriteErrorMessage('plain', t)).toBe('plain');
    // Words that only look like a refusal are no refusal: a host's own text,
    // a core error's detail.
    for (const words of [
      command('forbidden', 'server-refused: x'),
      new Error('server-refused: x'),
      coreError(Facts.plain('forbidden', 'server-refused: x')),
    ]) {
      expect(eventWriteRefusal(words)).toBeNull();
    }
  });
});

describe('writeNeverLanded', () => {
  it('holds for a refusing code, on either surface', () => {
    for (const code of ['conflict', 'forbidden', 'invalid_input', 'not_found', 'auth', 'unsupported']) {
      expect(writeNeverLanded(command(code, 'no')), code).toBe(true);
    }
    // The phone throws an Error with a code on it.
    expect(writeNeverLanded(Object.assign(new Error('no'), { code: 'conflict' }))).toBe(true);
  });

  it('holds for a refusal, whatever kind carried it, on iOS too', () => {
    // An unknown identity is a network error, but no request went out.
    expect(
      writeNeverLanded(coreError(Facts.refused('identity-unknown', 'me@example.org', 'network'))),
    ).toBe(true);
    expect(writeNeverLanded(iosError(Facts.refused('server-refused', 'quota')))).toBe(true);
  });

  it('never holds where the write may have reached the provider', () => {
    expect(writeNeverLanded(command('network', 'connection reset'))).toBe(false);
    expect(writeNeverLanded(command('protocol', 'unreadable answer'))).toBe(false);
    expect(writeNeverLanded(command('internal', 'cache write failed'))).toBe(false);
    // No code at all: on the phone, every code but three arrives this way.
    expect(writeNeverLanded(new Error('Call to function has been rejected.'))).toBe(false);
    expect(writeNeverLanded('offline')).toBe(false);
    expect(writeNeverLanded(null)).toBe(false);
  });
});

describe('eventWriteFailureReason', () => {
  it('gives the reason alone, never "nothing was changed"', () => {
    // For a sentence that goes on to say what DID change: a split's new
    // series that could not be taken back.
    for (const err of [
      coreError(Facts.plain('conflict', 'etag mismatch')),
      coreError(Facts.plain('forbidden', 'read-only calendar')),
      coreError(Facts.refused('reply-only-invitation', 'title')),
      coreError(Facts.refused('server-refused', 'quota', 'network')),
      coreError(Facts.refused('identity-unknown', 'me@example.org', 'network')),
      coreError(Facts.refused('occurrence-not-writable', '2026-08-24', 'invalid_input')),
    ]) {
      const reason = eventWriteFailureReason(err, t);
      expect(reason, err.message).not.toMatch(/nichts geändert|erneut/);
      expect(reason, err.message).not.toBe('');
    }
    expect(eventWriteFailureReason(command('conflict', 'etag mismatch'), t)).toMatch(
      /Stand auf dem Server hat sich inzwischen geändert/,
    );
    expect(eventWriteFailureReason(command('forbidden', 'read-only calendar'), t)).toMatch(
      /read-only calendar/,
    );
  });

  it('says that something is gone, without the id the error names', () => {
    const gone = Facts.plain('not_found', "the event '/cal/x.ics|uid' is not at its provider");
    const said =
      'Es gibt nicht mehr, was geändert werden sollte. Vielleicht wurde es anderswo gelöscht. ' +
      'Es wurde nichts geändert.';
    expect(eventWriteErrorMessage(coreError(gone), t)).toBe(said);
    expect(writeErrorMessage(iosError(gone), t)).toBe(said);
  });

  it('says any other kind in words, with the provider\'s text behind it', () => {
    // Never "network: …" in the middle of a sentence (Toni, 2026-12-16).
    expect(eventWriteFailureReason(command('network', 'connection reset'), t)).toBe(
      'die Verbindung zum Anbieter ist gescheitert (connection reset)',
    );
    expect(eventWriteFailureReason(command('auth', 'Vikunja HTTP 403'), t)).toBe(
      'der Anbieter hat den Zugang abgelehnt (Vikunja HTTP 403)',
    );
    // A provider's 404 with an empty body: a core error without a detail,
    // so the reason is the words alone, and the bare message its code, on
    // iOS too, where its object names its kind.
    const notFound = Facts.plain('not_found');
    expect(eventWriteFailureReason(coreError(notFound), t)).toBe('der Anbieter fand es nicht');
    const refused = Facts.plain('protocol');
    expect(eventWriteErrorMessage(coreError(refused), t)).toBe('protocol');
    expect(eventWriteErrorMessage(iosError(refused), t)).toBe('protocol');
    // An error with neither words nor a code: its name.
    expect(eventWriteErrorMessage(new Error(''), t)).toBe('Error');
    // An error without a code keeps its text.
    expect(eventWriteFailureReason(new Error('boom'), t)).toBe('boom');
  });

  it('says of a request never sent that nothing was changed, on every carrier (G9)', () => {
    // Its code is a lost answer's, which may have landed; its object says
    // `unreached`.
    const facts = Facts.unreached('connection refused');
    for (const err of [coreError(facts), androidError(facts), iosError(facts)]) {
      expect(codeOf(err)).toBe('network');
      expect(writeErrorOf(err)?.class).toBe('unreached');
      expect(eventWriteFailureReason(err, t)).toBe(
        'Aperio hat den Anbieter nicht erreicht (connection refused)',
      );
      const sentence =
        'Aperio hat den Anbieter nicht erreicht (connection refused). Es wurde nichts geändert.';
      expect(eventWriteErrorMessage(err, t)).toBe(sentence);
      expect(writeErrorMessage(err, t)).toBe(sentence);
      expect(writeNeverLanded(err)).toBe(true);
    }
  });

  it("says a code of the host's own by its text, never the code in the middle of a sentence", () => {
    // A file the desktop could not save, an invitation the phone cannot
    // answer from (stage 2-3c).
    expect(
      eventWriteFailureReason(command('invitation_file', 'could not save C:/x/Planning.ics'), t),
    ).toBe('could not save C:/x/Planning.ics');
    const android = Object.assign(
      new Error(
        "Call to function 'CalFfi.invitationMailJson' has been rejected.\n→ Caused by: no reply address",
      ),
      { code: 'invitation_no_reply_address' },
    );
    expect(eventWriteFailureReason(android, t)).toBe('no reply address');
    expect(
      writeFailureSentence(
        'dialogs.sendInvitation.failed',
        command('invitation_file', 'could not save C:/x/Planning.ics'),
        t,
        'message',
      ),
    ).toBe('Die Einladung konnte nicht verschickt werden: could not save C:/x/Planning.ics');
    // With no text, its code: never nothing.
    expect(eventWriteFailureReason(command('invitation_file', ''), t)).toBe('invitation_file');
    // The bare message, which stands alone, keeps it.
    expect(eventWriteErrorMessage(command('io', 'disk full'), t)).toBe('io: disk full');
  });
});

describe('a write Aperio will not risk', () => {
  it('reads as its own refusal, on either surface, and as nothing written', () => {
    // A CalDAV resource whose blocks name different organizers is not
    // written: the adapter says so with a refusal of its own.
    const err = coreError(Facts.refused('unsafe-to-write', 'mixed-organizers'));
    expect(eventWriteRefusal(err)?.refusal).toBe('unsafe-to-write');
    expect(eventWriteErrorMessage(err, t)).toMatch(/nicht sicher ändern/);
    expect(eventWriteErrorMessage(err, t)).not.toMatch(/mixed-organizers/);
    expect(eventWriteFailureReason(err, t)).not.toMatch(/nichts geändert/);
    expect(writeNeverLanded(err)).toBe(true);
  });

  it('counts a server that turned the write down as nothing written', () => {
    // 400, 429 and their kin, from every adapter's update (decision 147).
    const refused = coreError(Facts.refused('server-refused', 'HTTP 429'));
    expect(writeNeverLanded(refused)).toBe(true);
    expect(eventWriteErrorMessage(refused, t)).toMatch(
      /abgelehnt \(HTTP 429\)/,
    );
  });
});

describe('a device store the OS has not opened', () => {
  it('reads as its own refusal, behind the wrapper too, and as nothing written', () => {
    // The device adapter refuses every call without full access (decision
    // 171): a delete reported as done while nothing changed was the bug.
    const refused = Facts.refused('access-not-granted', 'calendars: Denied');
    const desktop = coreError(refused);
    const phone = iosError(refused, 'deleteEventById');
    for (const err of [desktop, phone]) {
      expect(eventWriteRefusal(err)?.refusal).toBe('access-not-granted');
      expect(eventWriteErrorMessage(err, t)).toMatch(/keinen Zugriff auf die Kalender/);
      expect(eventWriteErrorMessage(err, t)).not.toMatch(/Denied/);
    }
    expect(eventWriteFailureReason(desktop, t)).toMatch(/keinen Zugriff/);
    expect(writeNeverLanded(desktop)).toBe(true);
  });
});

describe('an all-day day in a time zone Aperio cannot read', () => {
  it('reads as its own refusal, behind the wrapper too, and as nothing written', () => {
    // Decision 237: Exchange stores the appointment in a zone with no clock
    // Aperio can compute, so its day is not moved; the title still saves.
    const refused = Facts.refused('day-zone-unreadable', 'no-zone');
    const desktop = coreError(refused);
    const phone = iosError(refused, 'updateEventJson');
    for (const err of [desktop, phone]) {
      expect(eventWriteRefusal(err)?.refusal).toBe('day-zone-unreadable');
      expect(eventWriteErrorMessage(err, t)).toBe(
        'Exchange speichert diesen Termin in einer Zeitzone, die Aperio nicht lesen kann. ' +
          'Seinen Tag kannst du deshalb hier nicht ändern; den Titel und anderes schon. ' +
          'Es wurde nichts geändert.',
      );
      expect(eventWriteErrorMessage(err, t)).not.toMatch(/no-zone/);
    }
    // The reason stands only in the split's sentences, about "die alte Serie".
    expect(eventWriteFailureReason(desktop, t)).toBe(
      'Exchange speichert sie in einer Zeitzone, die Aperio nicht lesen kann, ' +
        'deshalb lässt sich ihr Tag hier nicht ändern',
    );
    expect(writeNeverLanded(desktop)).toBe(true);
  });
});

describe('a series zone the calendar cannot store (decision 98a)', () => {
  it('names the city, not the zone id or the word for the log, and wrote nothing', () => {
    // Exchange refuses a series in a zone it, or this server, cannot store
    // rather than leave it on UTC; the zone is a fact of its own, the detail
    // a word for the log (stage 2-3f).
    const desktop = coreError(Facts.zoneNotStorable('America/Vancouver', 'not-on-server'));
    const phone = iosError(
      Facts.zoneNotStorable('America/Indiana/Indianapolis', 'other-clock'),
      'createEventJson',
    );
    expect(eventWriteRefusal(desktop)?.refusal).toBe('series-zone-not-storable');
    expect(eventWriteErrorMessage(desktop, t)).toBe(
      'Dieser Kalender kann die Zeitzone Vancouver für eine Serie nicht speichern. ' +
        'Ohne sie würde die Serie bei der Zeitumstellung verrutschen, deshalb wurde nichts gespeichert.',
    );
    expect(eventWriteErrorMessage(phone, t)).toContain('Zeitzone Indianapolis (Indiana) für');
    for (const err of [desktop, phone]) {
      expect(eventWriteErrorMessage(err, t)).not.toMatch(/\/|not-on-server|other-clock/);
    }
    expect(eventWriteFailureReason(desktop, t)).toBe(
      'dieser Kalender kann die Zeitzone Vancouver für eine Serie nicht speichern',
    );
    expect(writeNeverLanded(desktop)).toBe(true);
    // The phone's move, copy and carry screens say it through
    // writeErrorMessage, with the city too, never a bare placeholder.
    for (const err of [desktop, phone]) {
      expect(writeErrorMessage(err, t)).toBe(eventWriteErrorMessage(err, t));
      expect(writeErrorMessage(err, t)).not.toContain('{{');
    }
  });

  it('reads a zone the world list does not hold as its name', () => {
    const err = coreError(Facts.zoneNotStorable('EST5EDT', 'no-windows-zone'));
    expect(eventWriteErrorMessage(err, t)).toContain('Zeitzone EST5EDT für');
  });

  it('never reads the zone from the detail', () => {
    // A plugin built before stage 2-3f wrote the zone into the detail; the
    // detail is words for the log, never a zone to read out.
    const err = coreError(
      Facts.refused('series-zone-not-storable', 'America/Vancouver not-on-server', 'protocol'),
    );
    expect(eventWriteRefusal(err)?.refusal).toBe('series-zone-not-storable');
    expect(eventWriteErrorMessage(err, t)).not.toContain('Vancouver');
  });
});

describe('a repeat rule the calendar has no pattern for', () => {
  // Exchange and Microsoft 365: "the fifth Sunday" is none of their patterns.
  it('says so, that nothing was written, and never the part of the rule', () => {
    const refused = Facts.refused('rule-not-storable', 'BYDAY=5SU');
    for (const err of [iosError(refused, 'createEventJson'), androidError(refused)]) {
      expect(eventWriteRefusal(err)?.refusal).toBe('rule-not-storable');
      expect(writeNeverLanded(err)).toBe(true);
      expect(eventWriteErrorMessage(err, t)).toBe(
        'Dieser Kalender kann diese Wiederholung nicht speichern. Es wurde nichts geändert. ' +
          'Wähle eine andere Wiederholung oder einen anderen Kalender.',
      );
      expect(eventWriteFailureReason(err, t)).toBe(
        'dieser Kalender kann diese Wiederholung nicht speichern',
      );
    }
  });
});

describe('a series in a calendar without repeats (decision 138)', () => {
  const en = (key: string, values?: Record<string, unknown>): string =>
    i18n.getFixedT('en')(key, values as never) as unknown as string;
  // The phone's own calendars: the only ones that refuse a rule today.
  const refused = Facts.refused('series-not-storable', 'device-calendar-no-rule', 'unsupported');

  it('says so on every road, and that nothing was written', () => {
    for (const err of [iosError(refused, 'createEventJson'), androidError(refused)]) {
      expect(eventWriteRefusal(err)?.refusal).toBe('series-not-storable');
      // A move or a cut series deletes only after a create that landed.
      expect(writeNeverLanded(err)).toBe(true);
      const said =
        'Dieser Kalender kann keine Serientermine speichern. Es wurde nichts geändert. ' +
        'Wähle einen anderen Kalender.';
      expect(eventWriteErrorMessage(err, t)).toBe(said);
      expect(writeErrorMessage(err, t)).toBe(said);
      expect(eventWriteErrorMessage(err, en)).toBe(
        'This calendar cannot store repeating appointments. Nothing was changed. ' +
          'Choose another calendar.',
      );
      expect(eventWriteFailureReason(err, t)).toBe(
        'dieser Kalender kann keine Serientermine speichern',
      );
      expect(eventWriteFailureReason(err, en)).toBe(
        'this calendar cannot store repeating appointments',
      );
    }
  });
});

describe('a section that is full (TODO B14, Vikunja code 10004)', () => {
  const en = (key: string, values?: Record<string, unknown>): string =>
    i18n.getFixedT('en')(key, values as never) as unknown as string;
  const full = coreError(Facts.refused('section-full', 'vikunja-10004'));

  it('says a first request into a full section changed nothing, never a conflict', () => {
    expect(eventWriteRefusal(full)?.refusal).toBe('section-full');
    // A first request is a create, a move's copy or a reopen: Vikunja files
    // those into the default column first, which need not be the section
    // the user picked (review round 1).
    expect(writeErrorMessage(full, t)).toBe(
      'Der Abschnitt, in den der Anbieter die Aufgabe zuerst legt, ist voll; dort nimmt er keine weitere an. Es wurde nichts geändert.',
    );
    expect(writeErrorMessage(full, en)).toBe(
      'The section the provider files the task into first is full, and it takes no more tasks there. Nothing was changed.',
    );
    expect(writeNeverLanded(full)).toBe(true);
  });

  it('says an edit that stopped at a full section stands in part, the same on every surface', () => {
    const desktop = afterLanded(full, 'section');
    const stopped = Facts.partlySaved('section', Facts.refused('section-full', 'vikunja-10004'));
    const ios = iosError(stopped);
    const android = androidError(stopped);
    const said =
      'Die Änderung ist nur zum Teil gespeichert: Sie brach bei der Zuordnung zum Abschnitt ab. Grund: der Abschnitt ist voll, der Anbieter lässt dort keine weitere Aufgabe zu. Prüfe, was angekommen ist.';
    for (const err of [desktop, ios, android]) {
      expect(writeErrorMessage(err, t)).toBe(said);
      expect(writeNeverLanded(err)).toBe(false);
    }
    expect(writeErrorMessage(desktop, en)).toBe(
      "The change was only partly saved: it stopped while updating the task's section. Reason: the section is full, and the provider takes no more tasks there. Check what got through.",
    );
    expect(writeErrorMessage(desktop, t)).not.toMatch(/Stand auf dem Server|vikunja-10004|section-full/);
  });

  it('has every sentence in both languages', () => {
    for (const key of [
      'dialogs.event.writeError.sectionFull',
      'dialogs.event.writeError.reason.sectionFull',
    ]) {
      expect(i18n.exists(key, { lng: 'de' }), key).toBe(true);
      expect(i18n.exists(key, { lng: 'en' }), key).toBe(true);
      expect(t(key)).not.toBe(en(key));
    }
  });
});

describe('a save that would drop occurrences of a series', () => {
  it('reads as its own refusal, behind the wrapper too, says what and how many, and as nothing written', () => {
    // Decisions 243-253: Exchange drops a series' changed and deleted
    // occurrences when its start and end, its zone's clock or its pattern are
    // written again. Without consent nothing is sent; a path that does not ask
    // says what the save would rewrite and lose.
    const refused = Facts.exceptionsWouldBeLost({ rewrite: 'zone', changed: 1, deleted: 0 });
    const desktop = coreError(refused);
    const phone = iosError(refused, 'updateEventJson');
    for (const err of [desktop, phone]) {
      expect(eventWriteRefusal(err)?.refusal).toBe('exceptions-would-be-lost');
      expect(exceptionsLossOf(err)).toEqual({ rewrite: 'zone', changed: 1, deleted: 0 });
      expect(eventWriteErrorMessage(err, t)).toBe(
        'Diese Änderung gibt der Serie eine andere Zeitzone und schreibt dafür Beginn und Ende neu. ' +
          'Exchange verwirft dabei ein Vorkommen, das einzeln geändert wurde: Es nimmt wieder ' +
          'die Angaben der Serie an. Es wurde nichts geändert.',
      );
      expect(eventWriteErrorMessage(err, t)).not.toMatch(/exceptions-would-be-lost/);
    }
    expect(eventWriteFailureReason(desktop, t)).toBe(
      'Exchange würde dabei ihre geänderten und gelöschten Vorkommen verwerfen',
    );
    expect(writeNeverLanded(desktop)).toBe(true);
    // A refusal without its loss keeps the plain sentence: the detail, where
    // a plugin built before stage 2-3f wrote the loss, is never read.
    const older = coreError(Facts.refused('exceptions-would-be-lost', 'zone:1:0'));
    expect(exceptionsLossOf(older)).toBeNull();
    expect(eventWriteErrorMessage(older, t)).toBe(
      'Diese Änderung würde die Serie neu schreiben, und dabei verwirft Exchange ihre einzeln ' +
        'geänderten und gelöschten Vorkommen. Es wurde nichts geändert.',
    );
  });
});

describe('a write that needs the current copy, when it cannot be read', () => {
  it('says to try again, and counts as nothing written', () => {
    // An all-day day is never written blind: without the copy nothing is sent,
    // so a split can take its new part back (decision 144).
    const desktop = coreError(
      Facts.refused('copy-unreadable', 'EWS HTTP 503: Service Unavailable'),
    );
    const phone = iosError(Facts.refused('copy-unreadable', 'network down'), 'updateEventJson');
    for (const err of [desktop, phone]) {
      expect(eventWriteRefusal(err)?.refusal).toBe('copy-unreadable');
      expect(eventWriteErrorMessage(err, t)).toMatch(/aktuellen Stand dieses Termins nicht/);
      expect(eventWriteErrorMessage(err, t)).toMatch(/Versuche es gleich noch einmal/);
      expect(eventWriteErrorMessage(err, t)).not.toMatch(/503|network/);
    }
    expect(eventWriteFailureReason(desktop, t)).toBe(
      'Aperio konnte den aktuellen Stand nicht vom Server lesen',
    );
    expect(writeNeverLanded(desktop)).toBe(true);
  });
});

describe('any write on the phone, not only the event editor', () => {
  it('says a refusal as its sentence and anything else as before', async () => {
    const { writeErrorMessage } = await import('@aperio/shared');
    // A reminder ticked off without access: the task screens said this raw.
    const refused = iosError(Facts.refused('access-not-granted', 'reminders: Denied'));
    expect(writeErrorMessage(refused, t)).toMatch(/keinen Zugriff auf die Kalender und Erinnerungen/);
    const other = new Error('network down');
    expect(writeErrorMessage(other, t)).toBe('network down');
    expect(writeErrorMessage('plain', t)).toBe('plain');
    // A copy whose series would lose occurrences says what and how many, as
    // the desktop does (decisions 243-253).
    const loss = iosError(
      Facts.exceptionsWouldBeLost({ rewrite: 'slot', changed: 2, deleted: 0 }),
      'updateEventJson',
    );
    expect(writeErrorMessage(loss, t)).toBe(
      'Diese Änderung schreibt Beginn und Ende der Serie neu. Exchange verwirft dabei 2 Vorkommen, ' +
        'die einzeln geändert wurden: Sie nehmen wieder die Angaben der Serie an. Es wurde nichts geändert.',
    );
  });
});

describe('the shared rows, through both hosts and the core (stage 2-3d)', () => {
  /** The ways a core error's message reaches a surface: the desktop's command
   *  error, the phone's native error on Android with its code and on iOS
   *  without one, each behind Expo's words. */
  const carriers = (code: string, wire: string): unknown[] => [
    { code, message: wire },
    Object.assign(
      new Error(`Call to function 'CalFfi.updateTaskJson' has been rejected.\n\u2192 Caused by: ${wire}`),
      { code },
    ),
    new Error(`Calling the 'updateTaskJson' function has failed\n\u2192 Caused by: ${wire}`),
  ];

  it('reads every object a host writes as the core reads it, whatever carried it', () => {
    expect(outcome.rows.length).toBeGreaterThanOrEqual(30);
    for (const row of outcome.rows) {
      for (const err of carriers(row.code, row.wire)) {
        expect(writeErrorOf(err), row.log).toEqual(JSON.parse(row.wire));
        expect(codeOf(err), row.log).toBe(row.code);
        // A log line carries what the host wrote, behind Expo's words.
        expect(errorWireText(err), row.log).toBe(row.wire);
      }
    }
  });

  it('decides whether a write landed as the core does', () => {
    expect(outcome.landed.length).toBeGreaterThanOrEqual(25);
    for (const row of outcome.landed) {
      for (const err of carriers(row.code, row.wire)) {
        expect(landedOf(err), row.log).toBe(row.landed);
        expect(writeNeverLanded(err), row.log).toBe(row.landed === 'never');
      }
    }
  });

  it('reads when a task save completed its status as the core does (277)', () => {
    expect(outcome.status_landed.length).toBeGreaterThanOrEqual(10);
    for (const row of outcome.status_landed) {
      for (const err of carriers(row.code, row.wire)) {
        expect(writeStatusLanded(err), row.log).toBe(row.status_landed);
      }
    }
  });

  it('reads what a later request of a landed save leaves as the core does (277)', () => {
    expect(outcome.after_landed.length).toBeGreaterThanOrEqual(27);
    for (const row of outcome.after_landed) {
      for (const err of carriers(row.code, row.wire)) {
        const after = afterLanded(err, row.step);
        expect(after.code, row.log).toBe('network');
        expect(writeErrorOf(after), `${row.log} at ${row.step}`).toEqual(row.after_error);
        // Never "nothing was changed": something of the save stands.
        expect(writeNeverLanded(after), row.log).toBe(false);
      }
    }
  });

  it("reads a host's own error by its code, and as the cause of a save made in part", () => {
    expect(outcome.host_errors.length).toBeGreaterThanOrEqual(6);
    for (const row of outcome.host_errors) {
      const given = row.code == null ? new Error(row.message) : command(row.code, row.message);
      expect(writeErrorOf(given), row.message).toBeNull();
      expect(codeOf(given), row.message).toBe(row.code);
      expect(landedOf(given), row.message).toBe(row.landed);
      expect(errorMessageText(given), row.message).toBe(row.message);
      expect(writeErrorOf(afterLanded(given, row.step)), row.message).toEqual(row.after_error);
    }
  });

  it('says where a save stopped for every step the core names (PARTLY_SAVED_PARTS)', () => {
    // The fixture's words are the core's constants (checked in error.rs):
    // a renamed step in either language fails here.
    expect(outcome.partly_saved_parts.length).toBeGreaterThanOrEqual(5);
    for (const step of outcome.partly_saved_parts) {
      const said = writeErrorMessage(afterLanded(coreError(Facts.plain('auth', 'no')), step), t);
      expect(said, step).toMatch(/^Die Änderung ist nur zum Teil gespeichert: Sie brach .+ ab\./);
      expect(said, step).not.toContain('{{');
    }
  });
});

describe('a new series written in steps (decisions 202-213, 263-266)', () => {
  const de = i18n.getFixedT('de');
  const en = i18n.getFixedT('en');

  it('says the same with and without the wait the provider named', () => {
    const waiting = coreError(Facts.deletionsNotKept('busy', { waitSecs: 30 }));
    expect(metBusyProvider(waiting)).toBe(true);
    expect(metBusyProvider(coreError(Facts.busy({ waitSecs: 600 })))).toBe(true);
    for (const t of [de, en]) {
      expect(eventWriteErrorMessage(waiting, t)).toBe(
        eventWriteErrorMessage(coreError(Facts.deletionsNotKept('busy')), t),
      );
      expect(writeErrorMessage(coreError(Facts.busy({ waitSecs: 600 })), t)).toBe(
        writeErrorMessage(coreError(Facts.busy()), t),
      );
    }
  });

  it('keeps a leftover that arrives without a code, as on the iPhone (277)', () => {
    // Expo rejects on iOS with the message only, behind its words.
    for (const err of [
      iosError(Facts.partlySaved('assignees', Facts.busy())),
      iosError(Facts.createdMayStand('time')),
    ]) {
      const after = afterLanded(err, 'photo');
      expect(eventWriteLeftover(after), String(err)).not.toBeNull();
      expect(writeErrorMessage(after, t)).toBe(writeErrorMessage(err, t));
    }
    // Another item's, under a surface's step for other items, is read
    // through the wrapper too, and said under that step (round 2 of #309).
    const wrapped = iosError(Facts.partlySaved('assignees', Facts.busy()));
    expect(eventWriteLeftover(afterLanded(wrapped, 'cascade'))?.step).toBe('cascade');
  });

  it('says a busy provider after a landed request as the partly-saved sentence', () => {
    // With the part a known step writes.
    const busy = coreError(Facts.busy());
    expect(writeErrorMessage(afterLanded(busy, 'subtasks'), t)).toBe(
      'Die Änderung ist nur zum Teil gespeichert: Sie brach bei den übrigen Unteraufgaben ab, ' +
        'weil der Anbieter gerade ausgelastet ist. Prüfe, was angekommen ist, und versuche den Rest ' +
        'später noch einmal.',
    );
    expect(writeErrorMessage(afterLanded(busy, 'cascade'), t)).toBe(
      'Die Änderung ist nur zum Teil gespeichert, weil der Anbieter gerade ausgelastet ist. ' +
        'Prüfe sie und versuche den Rest später noch einmal.',
    );
    // Its cause is the busy refusal, without the wait it named.
    expect(writeErrorOf(afterLanded(coreError(Facts.busy({ waitSecs: 600 })), 'subtasks'))).toEqual(
      Facts.partlySaved('subtasks', Facts.busy()),
    );
  });

  it('says a save left in part for another cause with that cause in words (Toni, 2026-12-16)', () => {
    // A known step says where it stopped — never that only that part is
    // missing (review round 1 of #309) —; any other says "partly saved"
    // alone.
    expect(
      writeErrorMessage(afterLanded(coreError(Facts.plain('auth', 'token refused')), 'assignees'), t),
    ).toBe(
      'Die Änderung ist nur zum Teil gespeichert: Sie brach beim Speichern der Personen ab. Grund: der ' +
        'Anbieter hat den Zugang abgelehnt (token refused). Prüfe, was angekommen ist.',
    );
    expect(
      writeErrorMessage(afterLanded(coreError(Facts.plain('network', 'connection reset')), 'cascade'), t),
    ).toBe(
      'Die Änderung ist nur zum Teil gespeichert. Grund: die Verbindung zum Anbieter ist gescheitert ' +
        '(connection reset). Prüfe, was angekommen ist.',
    );
    // A refusal as the cause reads as its own reason.
    expect(
      eventWriteFailureReason(
        afterLanded(coreError(Facts.refused('server-refused', 'HTTP 400: bad')), 'photo'),
        t,
      ),
    ).toBe('die Änderung ist nur zum Teil gespeichert, denn der Server hat es abgelehnt (HTTP 400: bad)');
    // On iOS the host's code is lost: the cause is read from the object all
    // the same.
    const ios = iosError(Facts.partlySaved('status', Facts.plain('auth', 'token refused')));
    expect(eventWriteLeftover(ios)).toMatchObject({
      leftover: 'partly-saved',
      step: 'status',
      cause: { class: 'auth', detail: 'token refused' },
    });
    expect(writeStatusLanded(ios)).toBe(false);
    // The status step names no part: Todoist files a failed section move
    // under it while the status is still due (review round 2 of #309).
    expect(writeErrorMessage(ios, t)).toBe(
      'Die Änderung ist nur zum Teil gespeichert. Grund: der Anbieter hat den Zugang abgelehnt ' +
        '(token refused). Prüfe, was angekommen ist.',
    );
    // A surface's own error without a code is its cause as an internal one,
    // its text said in words.
    const own = afterLanded(new Error('Vikunja HTTP 403: nope'), 'parent');
    expect(writeErrorOf(own)).toEqual(
      Facts.partlySaved('parent', Facts.plain('internal', 'Vikunja HTTP 403: nope')),
    );
    expect(writeErrorMessage(own, t)).toBe(
      'Die Änderung ist nur zum Teil gespeichert: Sie brach bei der Zuordnung zur übergeordneten Aufgabe ab. ' +
        'Grund: in Aperio ist ein Fehler aufgetreten (Vikunja HTTP 403: nope). Prüfe, was angekommen ist.',
    );
    // In English too.
    const english = (k: string, v?: Record<string, unknown>) =>
      i18n.getFixedT('en')(k, v as never) as unknown as string;
    expect(
      writeErrorMessage(afterLanded(coreError(Facts.plain('auth', 'token refused')), 'section'), english),
    ).toBe(
      "The change was only partly saved: it stopped while updating the task's section. Reason: the provider " +
        'refused access (token refused). Check what got through.',
    );
  });

  it("says another item's save left in part under this save's step, with its cause (round 2 of #309)", () => {
    // A subtask's Todoist close lost its answer in the family's cascade: its
    // `status` step would read as the edited task's own.
    const child = coreError(Facts.partlySaved('status', Facts.plain('network', 'reset')));
    expect(writeErrorOf(afterLanded(child, 'cascade'))).toEqual(
      Facts.partlySaved('cascade', Facts.plain('network', 'reset')),
    );
    expect(writeErrorMessage(afterLanded(child, 'cascade'), t)).toBe(
      'Die Änderung ist nur zum Teil gespeichert. Grund: die Verbindung zum Anbieter ist gescheitert ' +
        '(reset). Prüfe, was angekommen ist.',
    );
    // A moved subtask whose own parent link met a busy provider: the subtasks,
    // never "the parent task".
    expect(
      writeErrorOf(afterLanded(coreError(Facts.partlySaved('parent', Facts.busy())), 'subtasks')),
    ).toEqual(Facts.partlySaved('subtasks', Facts.busy()));
    // A later step of the same item keeps the leftover's own step, as the
    // core does; a series that may stand is never re-stepped.
    const members = Facts.partlySaved('members', Facts.busy());
    expect(writeErrorOf(afterLanded(coreError(members), 'photo'))).toEqual(members);
    const mayStand = Facts.createdMayStand('time');
    expect(writeErrorOf(afterLanded(coreError(mayStand), 'subtasks'))).toEqual(mayStand);
  });

  it("says another task's save left in part under the day-start review's step (round 3 of #309)", () => {
    // "All to today" over several Vikunja tasks: one task's date landed, its
    // people met a busy provider. The bulk move touched no people.
    const other = coreError(Facts.partlySaved('assignees', Facts.busy()));
    for (const step of ['batch', 'undo']) {
      expect(writeErrorOf(afterLanded(other, step)), step).toEqual(
        Facts.partlySaved(step, Facts.busy()),
      );
      expect(writeErrorMessage(afterLanded(other, step), t), step).not.toMatch(/Personen/);
    }
  });

  it('reads several writes of which none landed and one may have as that one, never "partly saved" (#309)', () => {
    // A single check-off whose answer was lost: nothing surely stands.
    const lost = coreError(Facts.plain('network', 'connection reset'));
    const refused = coreError(Facts.plain('forbidden', 'no access'));
    const busy = coreError(Facts.busy());
    expect(failureOfWrites('cascade', [lost], false)).toBe(lost);
    // The checked task's own answer was lost: that alone, whatever a
    // relative said (round 1).
    expect(failureOfWrites('cascade', [lost, refused], false)).toBe(lost);
    expect(failureOfWrites('cascade', [lost, busy], false)).toBe(lost);
    // The checked task was turned down beside a relative that may have
    // taken the status: both (TODO B14, from round 2).
    const both = failureOfWrites('cascade', [refused, lost], false);
    expect(refusedBesideMayStand(both)).toEqual({ step: 'cascade', refused, mayStand: lost });
    expect(writeNeverLanded(both)).toBe(false);
    expect(eventWriteLeftover(both)).toBeNull();
    // A busy first failure beside one that may have landed stays partly
    // saved, as 277 decided: never "nothing was changed".
    expect(writeErrorOf(failureOfWrites('cascade', [busy, lost], false))).toEqual(
      Facts.partlySaved('cascade', Facts.busy()),
    );
    // Every write certainly changed nothing: the first as itself.
    expect(failureOfWrites('cascade', [refused], false)).toBe(refused);
    expect(failureOfWrites('cascade', [busy, refused], false)).toBe(busy);
    // A relative's save made in part beside a refused root: something of
    // the family stands, said under this step, never as the root's people
    // (round 3 of #309).
    const relative = coreError(Facts.partlySaved('assignees', Facts.busy()));
    expect(writeErrorOf(failureOfWrites('cascade', [refused, relative], false))).toEqual(
      Facts.partlySaved('cascade', Facts.busy()),
    );
    expect(writeErrorMessage(failureOfWrites('batch', [refused, relative], false), t)).not.toMatch(
      /Personen/,
    );
    // A series that may stand is never re-stepped.
    const mayStand = coreError(Facts.createdMayStand('time'));
    expect(writeErrorOf(failureOfWrites('cascade', [refused, mayStand], false))).toEqual(
      Facts.createdMayStand('time'),
    );
    // Another write landed: the change stands in part.
    expect(eventWriteLeftover(failureOfWrites('cascade', [lost], true))).toMatchObject({
      leftover: 'partly-saved',
      step: 'cascade',
      cause: { class: 'network', detail: 'connection reset' },
    });
  });

  it('says a series taken back in words, with the cancellation where invitees were invited', () => {
    expect(eventWriteErrorMessage(coreError(Facts.deletionsNotKept('no-occurrence')), t)).toBe(
      'Der Kalender hat die gelöschten oder geänderten Termine der neuen Serie nicht übernommen, deshalb hat ' +
        'Aperio die Serie wieder entfernt. Es wurde nichts geändert.',
    );
    expect(
      eventWriteErrorMessage(
        coreError(Facts.deletionsNotKept('after-control', { invited: true })),
        t,
      ),
    ).toBe(
      'Der Kalender hat die gelöschten oder geänderten Termine der neuen Serie nicht übernommen, deshalb hat ' +
        'Aperio die Serie wieder entfernt. Es wurde nichts geändert. Falls Einladungen verschickt wurden, ' +
        'haben die Eingeladenen auch die Absage bekommen.',
    );
    expect(eventWriteErrorMessage(coreError(Facts.deletionsNotKept('time')), t)).toMatch(
      /^Die einzelnen Termine der neuen Serie anzupassen, hat zu lange gedauert/,
    );
    // A machine word never reaches the reader.
    const invitedTime = coreError(Facts.deletionsNotKept('time', { invited: true }));
    expect(eventWriteErrorMessage(invitedTime, t)).not.toMatch(/deletions|invited|time\b/);
    const other = coreError(Facts.deletionsNotKept('x'));
    expect(writeNeverLanded(other)).toBe(true);
    expect(eventWriteFailureReason(other, t)).toBe(
      'der Kalender hat die gelöschten oder geänderten Termine der neuen Serie nicht übernommen',
    );
    // Out of time, the reason alone says so too (Ctrl+D's sentence uses it).
    expect(eventWriteFailureReason(invitedTime, t)).toBe(
      'die einzelnen Termine der neuen Serie anzupassen, hat zu lange gedauert',
    );
  });

  it('says that inviting failed, not that the calendar refused the deletions', () => {
    // The deletions were made and checked before the invitation went out.
    const turnedDown = coreError(Facts.deletionsNotKept('invitation'));
    expect(eventWriteErrorMessage(turnedDown, t)).toBe(
      'Das Einladen zur neuen Serie ist fehlgeschlagen, deshalb hat Aperio die Serie wieder ' +
        'entfernt. Es wurde nichts geändert. Prüfe die Eingeladenen und versuche es noch einmal.',
    );
    expect(
      eventWriteErrorMessage(coreError(Facts.deletionsNotKept('invitation', { invited: true })), t),
    ).toMatch(/noch einmal\. Falls Einladungen verschickt wurden, haben die Eingeladenen/);
    expect(eventWriteFailureReason(turnedDown, t)).toBe(
      'das Einladen zur neuen Serie ist fehlgeschlagen',
    );
  });

  it('says a series that may stand, behind the wrapper too, and never as nothing written', () => {
    const phone = iosError(Facts.createdMayStand('time', { invited: true }), 'createEventJson');
    const desktop = coreError(Facts.createdMayStand('create-answer-lost'));
    expect(eventWriteLeftover(phone)).toEqual({
      leftover: 'created-may-stand',
      key: 'dialogs.event.writeError.createdMayStand',
      invited: true,
      why: 'time',
      step: '',
      cause: null,
    });
    expect(eventWriteErrorMessage(phone, t)).toBe(
      'Im Kalender wurde eine neue Serie angelegt, ließ sich aber nicht fertigstellen, und Aperio ' +
        'konnte nicht alles davon wieder entfernen. Sie oder einzelne Termine daraus stehen dort ' +
        'möglicherweise zusätzlich. Bitte prüfe den Kalender. Möglicherweise haben die Eingeladenen eine Einladung bekommen.',
    );
    expect(eventWriteErrorMessage(desktop, t)).not.toMatch(/Eingeladenen/);
    expect(writeErrorMessage(phone, t)).toBe(eventWriteErrorMessage(phone, t));
    expect(eventWriteFailureReason(desktop, t)).toBe(
      'eine neue Serie wurde angelegt, ließ sich aber weder fertigstellen noch ganz wieder entfernen',
    );
    // Whatever kind carried it: what may stand was written.
    for (const kind of ['network', 'forbidden', 'conflict', 'not_found'] as const) {
      const carried = coreError({ ...Facts.createdMayStand('x'), class: kind });
      expect(writeNeverLanded(carried), kind).toBe(false);
    }
  });

  it('has every sentence in both languages', () => {
    for (const key of [
      'dialogs.event.writeError.deletionsNotKept',
      'dialogs.event.writeError.deletionsNotKeptTime',
      'dialogs.event.writeError.invitationFailed',
      'dialogs.event.writeError.invitationsCancelledToo',
      'dialogs.event.writeError.createdMayStand',
      'dialogs.event.writeError.invitationsMayHaveGone',
      'dialogs.event.writeError.reason.deletionsNotKept',
      'dialogs.event.writeError.reason.deletionsNotKeptTime',
      'dialogs.event.writeError.reason.invitationFailed',
      'dialogs.event.writeError.reason.createdMayStand',
    ]) {
      expect(i18n.exists(key, { lng: 'de' }), key).toBe(true);
      expect(i18n.exists(key, { lng: 'en' }), key).toBe(true);
      expect(de(key)).not.toBe(en(key));
    }
  });
});

describe('a provider that is busy (decisions 270, 276, 277)', () => {
  const de = i18n.getFixedT('de');
  const en = i18n.getFixedT('en');
  /** The ways a core error reaches a surface: the desktop's command error,
   *  and the phone's native error behind Expo's words, with its code on
   *  Android and without it on iOS. */
  const carriers = (facts: WriteError) => [coreError(facts), androidError(facts), iosError(facts)];

  it('says a busy provider in words, as nothing written, whatever carried it', () => {
    for (const err of carriers(Facts.busy({ detail: 'rate-limit' }))) {
      expect(eventWriteErrorMessage(err, t)).toBe(
        'Der Anbieter ist gerade ausgelastet. Es wurde nichts geändert. Versuche es später noch einmal.',
      );
      expect(writeErrorMessage(err, t)).toBe(eventWriteErrorMessage(err, t));
      expect(writeNeverLanded(err)).toBe(true);
      expect(eventWriteFailureReason(err, t)).toBe('der Anbieter ist gerade ausgelastet');
    }
    // No machine word reaches the reader, in either language.
    const english = eventWriteErrorMessage(coreError(Facts.busy()), (k, v) =>
      en(k, v as never) as unknown as string,
    );
    expect(english).toBe('The provider is busy right now. Nothing was changed. Try again later.');
    expect(english).not.toMatch(/429|provider-busy|rate/);
  });

  it('says a save that stands only in part, never as nothing written', () => {
    for (const err of carriers(Facts.partlySaved('color', Facts.busy()))) {
      expect(eventWriteErrorMessage(err, t)).toBe(
        'Die Änderung ist nur zum Teil gespeichert, weil der Anbieter gerade ausgelastet ist. ' +
          'Prüfe sie und versuche den Rest später noch einmal.',
      );
      expect(writeNeverLanded(err)).toBe(false);
      expect(eventWriteFailureReason(err, t)).toBe(
        'die Änderung ist nur zum Teil gespeichert, weil der Anbieter gerade ausgelastet ist',
      );
    }
  });

  it('says a new series taken back while the provider was busy', () => {
    expect(eventWriteErrorMessage(coreError(Facts.deletionsNotKept('busy', { invited: true })), t)).toBe(
      'Der Anbieter war ausgelastet, deshalb konnte Aperio die neue Serie nicht rechtzeitig ' +
        'fertigstellen und hat sie wieder entfernt. Es wurde nichts geändert. Versuche es später noch ' +
        'einmal. Falls Einladungen verschickt wurden, haben die Eingeladenen auch die Absage bekommen.',
    );
    expect(eventWriteFailureReason(coreError(Facts.deletionsNotKept('busy')), t)).toBe(
      'der Anbieter war ausgelastet, deshalb ließ sich die neue Serie nicht rechtzeitig fertigstellen',
    );
    // "Took too long" stays for a slow provider.
    expect(eventWriteErrorMessage(coreError(Facts.deletionsNotKept('time')), t)).toMatch(
      /hat zu lange gedauert/,
    );
  });

  it('says a save made in part without "invited", and its clause fits any frame', () => {
    const inPart = eventWriteLeftover(
      coreError({ ...Facts.partlySaved('x', Facts.busy()), invited: true }),
    );
    expect(inPart?.invited).toBe(false);
    expect(
      eventWriteLeftover(coreError(Facts.createdMayStand('time', { invited: true })))?.invited,
    ).toBe(true);
    expect(eventWriteFailureReason(coreError(Facts.partlySaved('members', Facts.busy())), t)).toBe(
      'die Änderung ist nur zum Teil gespeichert, weil der Anbieter gerade ausgelastet ist',
    );
  });

  it('never puts a worded reason in brackets, which carries the provider\'s text in its own (rounds 2 and 3 of #309)', () => {
    const frames = [
      'dialogs.eventGroupCarry.tailMayStand',
      'dialogs.eventGroupCarry.standaloneMayStand',
      'dialogs.event.thisAndFutureMaybeTwice',
      'dialogs.event.thisAndFutureUpdatedMaybeTwice',
      'dialogs.task.subtasks.draftMayStand',
      'dialogs.task.subtasks.draftMayStandThenRest',
      'dialogs.event.writeError.refusedBesideMayStand.family',
      'dialogs.event.writeError.refusedBesideMayStand.tasks',
      'dialogs.event.writeError.refusedBesideMayStand.other',
    ];
    for (const lng of ['de', 'en']) {
      const fixed = (key: string, values?: Record<string, unknown>): string =>
        i18n.getFixedT(lng)(key, values as never) as unknown as string;
      const reason = eventWriteFailureReason(coreError(Facts.plain('network', 'reset')), fixed);
      expect(reason, lng).toMatch(/\(reset\)$/);
      for (const frame of frames) {
        const sentence = fixed(frame, {
          reason,
          lost: reason,
          detail: reason,
          title: 'Team',
          draft: '„Milch“',
          titles: '„Brot“',
          count: 1,
          calendar: 'Arbeit',
          date: '5. Januar',
        });
        expect(sentence, `${lng} ${frame}`).toContain(reason);
        expect(sentence, `${lng} ${frame}`).not.toContain(`(${reason}`);
      }
    }
  });

  it('has every sentence in both languages', () => {
    for (const key of [
      'dialogs.event.writeError.refusedBesideMayStand.family',
      'dialogs.event.writeError.refusedBesideMayStand.tasks',
      'dialogs.event.writeError.refusedBesideMayStand.other',
      'dialogs.event.writeError.reason.refusedBesideMayStand',
      'dialogs.event.writeError.providerBusy',
      'dialogs.event.writeError.deletionsNotKeptBusy',
      'dialogs.event.writeError.partlySaved',
      'dialogs.event.writeError.reason.providerBusy',
      'dialogs.event.writeError.reason.deletionsNotKeptBusy',
      'dialogs.event.writeError.reason.partlySaved',
    ]) {
      expect(i18n.exists(key, { lng: 'de' }), key).toBe(true);
      expect(i18n.exists(key, { lng: 'en' }), key).toBe(true);
      expect(de(key), key).not.toBe(en(key));
    }
  });
});

describe('the writes of one action (decision 277)', () => {
  const busy = coreError(Facts.busy());
  const lost = coreError(Facts.plain('network', 'connection reset'));
  const run = (answers: unknown[], lanes?: string[]) => {
    const sent: number[] = [];
    let running = 0;
    let overlapped = false;
    const done = writeAll(
      'cascade',
      answers.map((_, i) => i),
      async (i) => {
        sent.push(i);
        running += 1;
        overlapped ||= running > 1;
        // A macrotask, as a real request is: a next write started a few
        // microtasks later would still overlap this one.
        await new Promise((resolve) => setTimeout(resolve, 0));
        running -= 1;
        if (answers[i] !== 'ok') throw answers[i];
      },
      lanes ? { laneOf: (i) => lanes[i] } : undefined,
    );
    return done.then((result) => ({ ...result, sent, overlapped }));
  };

  it('counts an item left alone as neither landed nor failed', async () => {
    const { landed, failure } = await writeAll('undo', [0, 1], async (i) => {
      if (i === 0) return LEFT_ALONE;
      throw lost;
    });
    expect(landed).toEqual([]);
    // Nothing landed beside the failure: never "partly saved".
    expect(failure).toBe(lost);
  });

  it('writes one after the other, never side by side', async () => {
    const { landed, failure, overlapped } = await run(['ok', 'ok', 'ok']);
    expect(landed).toEqual([0, 1, 2]);
    expect(failure).toBeNull();
    expect(overlapped).toBe(false);
  });

  it('gives back what the writes that landed answered, in their order', async () => {
    const { landed, saved } = await writeAll('batch', [0, 1, 2, 3], async (i) => {
      if (i === 0) return LEFT_ALONE;
      if (i === 1) throw lost;
      return `saved ${i}`;
    });
    expect(landed).toEqual([2, 3]);
    expect(saved).toEqual(['saved 2', 'saved 3']);
  });

  it('goes on after a busy refusal with what can wait, and holds back only the rest', async () => {
    const sent: number[] = [];
    const { landed, failure } = await writeAll(
      'batch',
      [0, 1, 2],
      async (i) => {
        sent.push(i);
        if (i === 0) throw busy;
      },
      { canWait: (i) => i === 2 },
    );
    expect(sent).toEqual([0, 2]);
    expect(landed).toEqual([2]);
    // The busy provider is said, and that the rest is saved.
    expect(writeNeverLanded(failure)).toBe(false);
    expect(eventWriteLeftover(failure)?.leftover).toBe('partly-saved');
  });

  it('says a busy refusal as nothing written, and sends nothing after it', async () => {
    const { landed, failure, sent } = await run([busy, 'ok', 'ok']);
    expect(sent).toEqual([0]);
    expect(landed).toEqual([]);
    expect(failure).toBe(busy);
    expect(writeNeverLanded(failure)).toBe(true);
  });

  it('goes on after any other failure', async () => {
    const { landed, sent } = await run([lost, 'ok']);
    expect(sent).toEqual([0, 1]);
    expect(landed).toEqual([1]);
  });

  it('never says nothing was changed while another write may have landed', async () => {
    // The lost answer comes first and may stand; the busy refusal after it
    // ends the batch.
    const { landed, failure } = await run([lost, busy]);
    expect(landed).toEqual([]);
    expect(writeNeverLanded(failure)).toBe(false);
    expect(eventWriteErrorMessage(failure, t)).not.toMatch(/Es wurde nichts geändert/);
  });

  it('says the rest as partly saved where another write landed', async () => {
    const { landed, failure, sent } = await run(['ok', busy, 'ok']);
    expect(sent).toEqual([0, 1]);
    expect(landed).toEqual([0]);
    expect(eventWriteLeftover(failure)?.leftover).toBe('partly-saved');
  });

  it("holds back only the busy provider's lane", async () => {
    const { landed, failure, sent } = await run([busy, 'ok', 'ok', 'ok'], ['a', 'a', 'b', 'a']);
    expect(sent).toEqual([0, 2]);
    expect(landed).toEqual([2]);
    // Another account's task landed: the rest stands in part, try later.
    expect(eventWriteLeftover(failure)).toMatchObject({
      leftover: 'partly-saved',
      cause: Facts.busy(),
    });
  });

  it('holds back the lane of a save a busy provider left in part', async () => {
    const partly = coreError(Facts.partlySaved('status', Facts.busy()));
    expect(metBusyProvider(partly)).toBe(true);
    expect(
      metBusyProvider(coreError(Facts.partlySaved('status', Facts.plain('not_found', 'gone')))),
    ).toBe(false);
    const { sent } = await run([partly, 'ok', 'ok'], ['a', 'a', 'b']);
    expect(sent).toEqual([0, 2]);
  });

  it('says the busy provider first where it held writes back', async () => {
    const refused = coreError(Facts.plain('forbidden', 'no access'));
    const { failure, sent } = await run([refused, busy, 'ok']);
    expect(sent).toEqual([0, 1]);
    expect(failure).toBe(busy);
    expect(writeErrorMessage(failure, t)).toMatch(/später/);
  });

  it('keeps the first failure first where nothing was held back', async () => {
    const refused = coreError(Facts.plain('forbidden', 'no access'));
    const { failure } = await run([refused, busy]);
    expect(failure).toBe(refused);
  });

  it('gives each task its account as its lane, else its list', () => {
    const laneOf = taskLane((listId) => (listId === 'l1' ? 'acc' : undefined));
    expect(laneOf({ list_id: 'l1' })).toBe('account:acc');
    expect(laneOf({ list_id: 'l2' })).toBe('list:l2');
  });
});

describe('a refusal beside a write whose answer was lost (TODO B14, from round 2 of #309)', () => {
  const refused = coreError(Facts.plain('forbidden', 'no access'));
  const lost = coreError(Facts.plain('network', 'connection reset'));
  const en = (key: string, values?: Record<string, unknown>): string =>
    i18n.getFixedT('en')(key, values as never) as unknown as string;

  it('names both, never "nothing was changed"', () => {
    const family = failureOfWrites('cascade', [refused, lost], false);
    expect(writeErrorMessage(family, t)).toBe(
      'Diese Änderung ist nicht angekommen, denn der Anbieter erlaubt es nicht (no access). ' +
        'Ob eine andere Aufgabe darüber oder darunter den neuen Status übernommen hat, ist unklar, ' +
        'denn die Verbindung zum Anbieter ist gescheitert (connection reset). Prüfe, was angekommen ist.',
    );
    expect(writeErrorMessage(family, t)).toBe(eventWriteErrorMessage(family, t));
    expect(writeErrorMessage(family, en)).toBe(
      'This change did not get through, because the provider does not allow it (no access). ' +
        'Whether another task above or below it took the new status is unclear, ' +
        'because the connection to the provider failed (connection reset). Check what got through.',
    );
    // The day-start review's writes have no first task of their own: any
    // refusal counts, in either order.
    for (const failures of [[refused, lost], [lost, refused]]) {
      const tasks = failureOfWrites('batch', failures, false);
      expect(refusedBesideMayStand(tasks)?.step).toBe('batch');
      expect(writeErrorMessage(tasks, t)).toBe(
        'Bei einer der Aufgaben ist die Änderung nicht angekommen, denn der Anbieter erlaubt es nicht (no access). ' +
          'Ob die Änderung bei einer anderen angekommen ist, ist unklar, ' +
          'denn die Verbindung zum Anbieter ist gescheitert (connection reset). Prüfe, was angekommen ist.',
      );
    }
    for (const said of [
      writeErrorMessage(family, t),
      writeErrorMessage(failureOfWrites('undo', [lost, refused], false), t),
      writeErrorMessage(family, en),
    ]) {
      expect(said).not.toMatch(/nichts geändert|Nothing was changed/);
    }
  });

  it('gives both as a reason for a frame of the caller\'s', () => {
    expect(eventWriteFailureReason(failureOfWrites('undo', [refused, lost], false), t)).toBe(
      'der Anbieter erlaubt es nicht (no access); ob ein anderer Teil angekommen ist, ist unklar, ' +
        'denn die Verbindung zum Anbieter ist gescheitert (connection reset)',
    );
  });

  it('reads as the refusal where an earlier part of the save landed', () => {
    expect(
      writeErrorOf(afterLanded(failureOfWrites('cascade', [refused, lost], false), 'cascade')),
    ).toEqual(Facts.partlySaved('cascade', Facts.plain('forbidden', 'no access')));
  });

  it("reads a refusal by its object behind Expo's words, not a host's text without a code", () => {
    const wrapped = iosError(Facts.refused('server-refused', '403'));
    expect(refusedBesideMayStand(failureOfWrites('cascade', [wrapped, lost], false))).not.toBeNull();
    // A host's own error without a code is no refusal, so the lost answer is
    // said by itself.
    const bare = new Error('no access');
    expect(refusedBesideMayStand(failureOfWrites('cascade', [bare, lost], false))).toBeNull();
  });

  it('comes out of writeAll for the day-start review', async () => {
    for (const answers of [[refused, lost], [lost, refused]]) {
      const { landed, failure } = await writeAll('batch', [0, 1], (i) => Promise.reject(answers[i]));
      expect(landed).toEqual([]);
      expect(refusedBesideMayStand(failure)?.step).toBe('batch');
    }
  });
});

describe('removing the original after its copy landed (decision 277)', () => {
  it('says whether the original went', async () => {
    await expect(removeOriginalAfterCopy('skip', () => Promise.resolve())).resolves.toBe(true);
    // A busy provider kept it: the caller says where it stayed.
    await expect(
      removeOriginalAfterCopy('skip', () => Promise.reject(coreError(Facts.busy()))),
    ).resolves.toBe(false);
  });

  it('reads any other failure as a later step, never as nothing written', async () => {
    const refused = coreError(Facts.refused('server-refused', '403'));
    expect(eventWriteErrorMessage(refused, t)).toMatch(/nichts geändert/);
    const failure = await removeOriginalAfterCopy('skip', () => Promise.reject(refused)).catch(
      (err: unknown) => err,
    );
    expect(writeNeverLanded(failure)).toBe(false);
    expect(eventWriteErrorMessage(failure, t)).not.toMatch(/nichts geändert/);
  });
});

describe('the reasons a frame about anything embeds (decision 273)', () => {
  // The frames that say a meeting, an undo, a duplicate or a draft could not
  // be done take the reason of any write: none may point back at a noun the
  // frame never named ("sie" for a series, "ihn" for an event).
  const de = i18n.getFixedT('de');
  const reasons = [
    'deletionsNotKept',
    'deletionsNotKeptTime',
    'deletionsNotKeptBusy',
    'changedOnServer',
    'unsafeToWrite',
    'copyUnreadable',
    'forbidden',
    'serverRefused',
    'providerBusy',
    'replyOnly',
    'identityUnknown',
    'accessNotGranted',
    'code.auth',
    'code.notFound',
    'code.network',
    'code.unreached',
    'code.protocol',
    'code.invalidInput',
    'code.internal',
    'partlySavedBecause',
    'refusedBesideMayStand',
  ];

  it('names nothing the frame does not', () => {
    for (const key of reasons) {
      const reason = de(`dialogs.event.writeError.reason.${key}`, {
        detail: '403',
        reason: 'der Anbieter fand es nicht',
        lost: 'die Verbindung zum Anbieter ist gescheitert',
      }) as string;
      expect(reason, key).not.toMatch(/(^| )(sie|ihn|ihm|ihr|ihre|ihren|ihrer)( |,|$)/i);
      expect(reason, key).not.toContain('{{');
      for (const frame of ['toast.undoFailed', 'conferencing.meetingFailed', 'actions.duplicateFailed']) {
        const sentence = de(frame, { reason, message: reason, title: 'Standup' }) as string;
        expect(sentence, `${frame} ${key}`).toContain(reason);
      }
    }
  });
});

describe('familyNotAllSentence', () => {
  const landedWithStatus = coreError(Facts.partlySaved('assignees', Facts.busy()));
  const statusMissed = coreError(Facts.partlySaved('status', Facts.busy()));
  const busy = coreError(Facts.busy());

  it('says the first write that kept its old status, with its reason', () => {
    expect(familyNotAllSentence([landedWithStatus, busy, statusMissed], t)).toBe(
      'Nicht jede Aufgabe darüber oder darunter hat den neuen Status übernommen: der Anbieter ist gerade ausgelastet.',
    );
    expect(familyNotAllSentence([statusMissed], t)).toMatch(/^Nicht jede Aufgabe/);
  });

  it('says nothing where every write took the new status (review round 21 of #128)', () => {
    expect(familyNotAllSentence([], t)).toBe('');
    expect(familyNotAllSentence([landedWithStatus, landedWithStatus], t)).toBe('');
  });
});
