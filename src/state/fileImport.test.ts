import { describe, expect, it } from 'vitest';
import {
  importConfirmation,
  oneQuestion,
  alreadyHeld,
  heldSentence,
  heldStatusSentence,
  importedCreate,
  importedNotice,
  importEditorPeople,
  importFailureSentence,
  importInto,
  importIntoSentence,
  importOwner,
  importPeople,
  importRowLabel,
  importSpan,
  importWhen,
  IntoCalendarRefusedError,
  invitationListSentence,
  partlyImportedSentence,
  rechosenForHeld,
  skippedSentence,
  zoneRefusedRows,
  zoneRefusedSentence,
  type ImportedEvent,
  type WriteError,
} from '@aperio/shared';

import i18n from '../i18n';
import { Facts, androidError, coreError, iosError } from '../testing/coreErrors';

/**
 * The file-import rules both shells share (`shared/fileImport.ts`): which
 * appointment the editor gets, and how what was left out, or what failed, is
 * said.
 */

const t = (key: string, values?: Record<string, unknown>) => i18n.t(key, values);

const invitation: ImportedEvent = {
  title: 'Projektbesprechung',
  start: '2026-11-18T13:00:00Z',
  end: '2026-11-18T14:00:00Z',
  all_day: false,
  reminders: [],
  attendees: ['Max <max@example.org>'],
  organizer: 'erika@example.org',
};

describe('importOwner', () => {
  it('tells nobody, the account and someone else apart, and waits for the address', () => {
    const { organizer: _organizer, ...noOrganizer } = invitation;
    expect(importOwner(noOrganizer, 'toni@example.org')).toBe('none');
    expect(importOwner(invitation, undefined)).toBe('checking');
    expect(importOwner(invitation, 'MAILTO:Erika@Example.org')).toBe('me');
    expect(importOwner(invitation, 'toni@example.org')).toBe('someone-else');
    expect(importOwner(invitation, null)).toBe('someone-else');
  });
});

describe('importInto', () => {
  it('keeps an invitation where the calendar keeps invitations, and sets it aside elsewhere', () => {
    expect(importInto('someone-else', { invitation_import: 'kept' })).toEqual({
      kind: 'invitation',
      tentative: false,
    });
    expect(importInto('someone-else', { invitation_import: 'kept-tentative' })).toEqual({
      kind: 'invitation',
      tentative: true,
    });
    expect(importInto('someone-else', { invitation_import: 'not-kept' })).toEqual({
      kind: 'set-aside',
    });
    // A listing from before the flag existed keeps nothing.
    expect(importInto('someone-else', {})).toEqual({ kind: 'set-aside' });
    expect(importInto('me', { invitation_import: 'not-kept' })).toEqual({ kind: 'new' });
    expect(importInto('none', { invitation_import: 'kept' })).toEqual({ kind: 'new' });
    expect(importInto('checking', { invitation_import: 'kept' })).toEqual({ kind: 'checking' });
  });
});

describe('importPeople', () => {
  it('writes an invitation as someone else’s, a set-aside one without people, an own one as new', () => {
    expect(importPeople(invitation, { kind: 'invitation', tentative: false })).toEqual({
      attendees: ['Max <max@example.org>'],
      organizer: 'erika@example.org',
      organized_elsewhere: true,
      keeps_invitation: true,
    });
    expect(importPeople(invitation, { kind: 'set-aside' })).toEqual({
      attendees: [],
      organizer: null,
      organized_elsewhere: false,
      keeps_invitation: false,
    });
    // The account's own meeting names itself as organizer, so the host keeps
    // the account out of its invitees.
    expect(importPeople(invitation, { kind: 'new' })).toEqual({
      attendees: ['Max <max@example.org>'],
      organizer: 'erika@example.org',
      organized_elsewhere: false,
      keeps_invitation: false,
    });
  });
});

describe('importIntoSentence', () => {
  it('says what happens to an invitation in the calendar, and nothing for a new one', () => {
    expect(importIntoSentence(invitation, { kind: 'invitation', tentative: false }, 'Arbeit', t)).toBe(
      'Eine Einladung von erika@example.org: Organisator und Teilnehmer bleiben, und niemand wird benachrichtigt.',
    );
    expect(importIntoSentence(invitation, { kind: 'invitation', tentative: true }, 'Arbeit', t)).toMatch(
      /Deine Antwort steht danach auf „Mit Vorbehalt“/,
    );
    // Set aside: asked on "Anlegen" instead (importConfirmation, 2026-11-30).
    expect(importIntoSentence(invitation, { kind: 'set-aside' }, 'Arbeit', t)).toBeNull();
    expect(importIntoSentence(invitation, { kind: 'new' }, 'Arbeit', t)).toBeNull();
  });
});

describe('skippedSentence', () => {
  it('names each part by its kind and title, never a count', () => {
    expect(
      skippedSentence(
        [
          { kind: 'task', title: 'Geschenke besorgen' },
          { kind: 'journal' },
          { kind: 'reply', title: 'Angenommen: Budget' },
        ],
        t,
      ),
    ).toBe(
      'Nicht übernommen: die Aufgabe „Geschenke besorgen“, eine Notiz ohne Titel und die ' +
        'Antwort „Angenommen: Budget“.',
    );
    expect(skippedSentence([], t)).toBeNull();
  });
});

describe('importFailureSentence', () => {
  it('says each kind of failure in words, never the plugin’s English', () => {
    // A read of a file fails only with a core error (stage 2-3a), the same
    // on the desktop, under Android and on iOS, where Expo drops the code.
    const said = (facts: WriteError) =>
      [coreError(facts), androidError(facts, 'readImportFileJson'), iosError(facts, 'readImportFileJson')].map(
        (err) => importFailureSentence('a.ics', err, t),
      );
    const each = (sentence: string) => [sentence, sentence, sentence];
    expect(said(Facts.plain('unsupported', 'no import format reads a.ics'))).toEqual(
      each('„a.ics“ ließ sich nicht importieren: Aperio kann Dateien dieser Art nicht importieren.'),
    );
    expect(
      said(Facts.readRefused('import-too-large', 'a.ics is 30 bytes', 'invalid_input')),
    ).toEqual(each('„a.ics“ ließ sich nicht importieren: Die Datei ist größer als 25 MB.'));
    expect(said(Facts.plain('invalid_input', 'the file holds no calendar'))).toEqual(
      each(
        '„a.ics“ ließ sich nicht importieren: Die Datei ist keine Kalenderdatei oder beschädigt. ' +
          'Einzelheiten stehen im Protokoll.',
      ),
    );
    expect(said(Facts.plain('internal', 'could not open a.ics'))).toEqual(
      each(
        '„a.ics“ ließ sich nicht importieren: Die Datei ließ sich nicht öffnen. Einzelheiten ' +
          'stehen im Protokoll.',
      ),
    );
  });
});

describe('importSpan', () => {
  it('runs from the earliest start to the latest end, a minute wider', () => {
    const at = (start: string, end: string): ImportedEvent => ({ ...invitation, start, end });
    expect(
      importSpan([
        at('2026-11-18T13:00:00Z', '2026-11-18T14:00:00Z'),
        // An offset is read as the instant it is, never compared as text.
        at('2026-11-18T10:00:00+01:00', '2026-11-18T10:00:00+01:00'),
      ]),
    ).toEqual({ start: '2026-11-18T08:59:00.000Z', end: '2026-11-18T14:01:00.000Z' });
    expect(importSpan([])).toBeNull();
  });
});

describe('alreadyHeld', () => {
  it('finds what the calendar holds by the UID, and nothing without one', () => {
    const events: ImportedEvent[] = [
      { ...invitation, uid: 'kept@example.org' },
      { ...invitation, uid: 'new@example.org' },
      { ...invitation },
      { ...invitation, uid: '  ' },
    ];
    const rows = [{ ical_uid: ' kept@example.org ' }, { ical_uid: null }, {}, { ical_uid: '  ' }];
    expect([...alreadyHeld(events, rows)]).toEqual([0]);
  });
});

describe('importEditorPeople', () => {
  const form = ['Max <max@example.org>', 'neu@example.org'];
  it('writes a kept invitation as the file has it, whatever the form holds', () => {
    expect(
      importEditorPeople(invitation, { kind: 'invitation', tentative: true }, form),
    ).toEqual({
      attendees: ['Max <max@example.org>'],
      organizer: 'erika@example.org',
      organized_elsewhere: true,
      keeps_invitation: true,
    });
  });
  it('carries the form, and names the organizer of the account’s own meeting', () => {
    expect(importEditorPeople(invitation, { kind: 'new' }, form)).toEqual({
      attendees: form,
      organizer: 'erika@example.org',
      organized_elsewhere: false,
      keeps_invitation: false,
    });
    expect(importEditorPeople(invitation, { kind: 'set-aside' }, [])).toEqual({
      attendees: [],
      organizer: null,
      organized_elsewhere: false,
      keeps_invitation: false,
    });
    expect(importEditorPeople(null, null, form)).toEqual({
      attendees: form,
      organizer: null,
      organized_elsewhere: false,
      keeps_invitation: false,
    });
  });
});

describe('partlyImportedSentence', () => {
  it('names each one that did not arrive with its own reason, and nothing after', () => {
    // As the host hands it over: CalDAV's 412, a conflict, with the refusal
    // `uid-taken`.
    const taken = coreError(Facts.refused('uid-taken', 'jf-1@example.org', 'conflict'));
    const sentence = partlyImportedSentence(
      [
        { title: 'Jour fixe', err: taken },
        { title: 'Budget', err: { code: 'conflict', message: 'etag' } },
      ],
      1,
      3,
      'Arbeit',
      t,
    );
    expect(sentence).toBe(
      `1 von 3 Terminen in „Arbeit“ importiert. Nicht importiert: „Jour fixe“ – ${t(
        'dialogs.event.writeError.reason.uidTaken',
        { detail: 'jf-1@example.org' },
      )} und „Budget“ – ${t('dialogs.event.writeError.reason.changedOnServer')}.`,
    );
    expect(partlyImportedSentence([{ title: 'A', err: taken }], 0, 1, 'Arbeit', t)).toMatch(
      /^0 von 1 Termin in „Arbeit“ importiert\./,
    );
  });

  it('ends a busy one with "try again later" (decision 272)', () => {
    // Review round 15 of #128: the list embedded the busy reason alone.
    const busy = coreError(Facts.busy());
    expect(partlyImportedSentence([{ title: 'Budget', err: busy }], 1, 2, 'Arbeit', t)).toBe(
      `1 von 2 Terminen in „Arbeit“ importiert. Nicht importiert: „Budget“ – ${t(
        'dialogs.event.writeError.reason.providerBusy',
      )}. ${t('common.tryAgainLater')}`,
    );
  });

  it('names one that stands in part apart, and offers no try again for it', () => {
    // Review round 15 of #128: a create that landed and failed later read as
    // "not imported", and the list offered it again.
    const inPart = coreError(Facts.partlySaved('reply', Facts.busy()));
    const sentence = partlyImportedSentence([], 1, 2, 'Arbeit', t, [
      { title: 'Jour fixe', err: inPart },
    ]);
    expect(sentence).toBe(
      `1 von 2 Terminen ganz in „Arbeit“ importiert. Vielleicht nicht ganz angekommen, prüfe ` +
        `ihn im Kalender: „Jour fixe“ – ${t('dialogs.event.writeError.reason.partlySaved')}.`,
    );
    // Two: the plural (review round 16 of #128).
    expect(
      partlyImportedSentence([], 0, 2, 'Arbeit', t, [
        { title: 'Jour fixe', err: inPart },
        { title: 'Budget', err: inPart },
      ]),
    ).toMatch(/Vielleicht nicht ganz angekommen, prüfe sie im Kalender: „Jour fixe“/);
    expect(sentence).not.toMatch(/Nicht importiert/);
  });
});

describe('rechosenForHeld', () => {
  it('unchecks what the calendar holds and checks again what only the one before held', () => {
    // Rows 0-3 chosen; row 3 unchecked by the person. The calendar asked before
    // held rows 1 and 2 (unchecked then); this one holds 2 and 3.
    const next = rechosenForHeld(new Set([0]), new Set([1, 2]), new Set([2, 3]));
    expect([...next].sort()).toEqual([0, 1]);
    // Nothing held: every choice stays.
    expect([...rechosenForHeld(new Set([0, 2]), new Set(), new Set())].sort()).toEqual([0, 2]);
  });
});

describe('heldStatusSentence', () => {
  const events: ImportedEvent[] = [
    { ...invitation, title: 'Jour fixe', uid: 'jf@example.org' },
    { ...invitation, title: 'Budget', uid: 'b@example.org' },
  ];
  it('says what is asked, what failed, and names what the calendar holds', () => {
    expect(heldStatusSentence(events, { status: 'checking' }, 'Arbeit', t)).toBe(
      'Aperio prüft, was davon schon in „Arbeit“ steht …',
    );
    expect(heldStatusSentence(events, { status: 'failed' }, 'Arbeit', t)).toBe(
      'Aperio konnte nicht prüfen, was davon schon in „Arbeit“ steht.',
    );
    expect(heldStatusSentence(events, { status: 'known', held: new Set() }, 'Arbeit', t)).toBe(
      'Nichts davon steht schon in „Arbeit“.',
    );
    // A calendar that keeps no file's UID is not asked, and says why.
    expect(heldStatusSentence(events, { status: 'unknowable' }, 'Google', t)).toBe(
      '„Google“ behält die Kennung einer Datei nicht: Aperio kann dort nicht erkennen, was ' +
        'davon schon da ist.',
    );
    expect(
      heldStatusSentence(events, { status: 'known', held: new Set([0, 1]) }, 'Arbeit', t),
    ).toBe(
      'Schon in „Arbeit“: „Jour fixe“ und „Budget“. Abgewählt; wer einen anwählt, importiert ' +
        'ihn als Kopie.',
    );
    expect(heldSentence(events, new Set([1]), 'Arbeit', t)).toMatch(/^Schon in „Arbeit“: „Budget“\./);
  });
  it('says nothing for a file that names no UID', () => {
    const noUid = events.map(({ uid: _uid, ...event }) => event);
    expect(heldStatusSentence(noUid, { status: 'checking' }, 'Arbeit', t)).toBeNull();
  });
});

describe('invitationListSentence', () => {
  it('says how the calendar takes the invitations, once whose they are is known', () => {
    const newOne = { kind: 'new' } as const;
    expect(invitationListSentence([newOne], 'Arbeit', t)).toBeNull();
    expect(
      invitationListSentence([newOne, { kind: 'checking' }], 'Arbeit', t),
    ).toBeNull();
    expect(
      invitationListSentence([newOne, { kind: 'invitation', tentative: false }], 'Arbeit', t),
    ).toBe(t('fileImport.invitation.listKept', { calendar: 'Arbeit' }));
    expect(
      invitationListSentence([{ kind: 'invitation', tentative: true }], 'Arbeit', t),
    ).toBe(t('fileImport.invitation.listKeptTentative', { calendar: 'Arbeit' }));
    // Set aside: asked on import instead (importConfirmation, 2026-11-30).
    expect(invitationListSentence([{ kind: 'set-aside' }], 'Arbeit', t)).toBeNull();
  });
});

describe('importWhen and importRowLabel', () => {
  const format = {
    date: (at: Date) => at.toISOString().slice(0, 10),
    time: (at: Date) => at.toISOString().slice(11, 16),
  };
  it('says the day, the times or all day, and a series', () => {
    expect(importWhen(invitation, format, t)).toBe('2026-11-18, 13:00–14:00');
    expect(importWhen({ ...invitation, all_day: true }, format, t)).toBe('2026-11-18, ganztägig');
    expect(
      importWhen(
        { ...invitation, recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] } },
        format,
        t,
      ),
    ).toBe('2026-11-18, 13:00–14:00, Serie');
  });
  it('names a held row, and the copy it becomes while checked', () => {
    expect(importRowLabel(invitation, 'morgen', false, true, 'Arbeit', t)).toBe(
      'Projektbesprechung, morgen',
    );
    expect(importRowLabel(invitation, 'morgen', true, false, 'Arbeit', t)).toBe(
      'Projektbesprechung, morgen, steht schon in „Arbeit“',
    );
    expect(importRowLabel(invitation, 'morgen', true, true, 'Arbeit', t)).toBe(
      'Projektbesprechung, morgen, steht schon in „Arbeit“, wird als Kopie importiert',
    );
  });
});

describe('importedCreate', () => {
  const entry: ImportedEvent = { ...invitation, uid: 'pb@example.org' };
  it('writes an invitation as theirs, telling nobody, under the file’s UID', () => {
    const create = importedCreate(
      entry,
      { kind: 'invitation', tentative: false },
      { id: 'cal-1' },
      false,
    );
    expect(create).toMatchObject({
      calendar_id: 'cal-1',
      title: 'Projektbesprechung',
      organizer: 'erika@example.org',
      organized_elsewhere: true,
      keeps_invitation: true,
      attendees: ['Max <max@example.org>'],
      send_invitations: false,
      uid_to_keep: 'pb@example.org',
      use_calendar_defaults: true,
    });
  });
  it('makes a held one a copy, and keeps the file’s alarms as the choice', () => {
    const withAlarm: ImportedEvent = {
      ...entry,
      reminders: [{ kind: { type: 'relative', minutes_before: 15 }, sound: null }],
    };
    const create = importedCreate(withAlarm, { kind: 'set-aside' }, { id: 'cal-1' }, true);
    expect(create.uid_to_keep).toBeNull();
    expect(create.use_calendar_defaults).toBe(false);
    expect(create.attendees).toEqual([]);
    expect(create.keeps_invitation).toBe(false);
  });
});

// The rows of a file a calendar cannot take for their zones (K3, stage 3
// step 3.5 of DESIGN-event-time-zone.md): judged by the core as a copy is
// (`zonesIntoCalendar`), unchecked with the reason, named once the rest is
// imported, and never written.
describe('zones the calendar cannot take (K3)', () => {
  const NEW_YORK = 'America/New_York';
  const BERLIN = 'Europe/Berlin';
  const calendar = (time_zones: 'all' | 'none' | string[], end_zone = true) => ({
    id: 'cal-1',
    time_zones,
    end_zone,
    occurrence_zone: false,
    clears_zone: true,
  });
  const zoned = (title: string, tzid: string | undefined, end_tzid = tzid): ImportedEvent => ({
    ...invitation,
    title,
    tzid,
    end_tzid,
  });
  const file = [
    zoned('Berlin', BERLIN),
    zoned('New York', NEW_YORK),
    zoned('Flug', BERLIN, NEW_YORK),
    { ...zoned('Messe', NEW_YORK), all_day: true },
    zoned('Ohne Zone', undefined),
  ];

  it('refuses a zone the list lacks, and an end of its own where none is kept', () => {
    expect([...zoneRefusedRows(file, calendar([BERLIN]))]).toEqual([
      [1, { reason: 'not_storable', edge: 'start', zone: NEW_YORK }],
      [2, { reason: 'not_storable', edge: 'end', zone: NEW_YORK }],
      // All-day keeps the zones it carries and is never refused (46a, 47a).
    ]);
    expect([...zoneRefusedRows(file, calendar('all', false))]).toEqual([
      [2, { reason: 'end_zone' }],
    ]);
  });

  it('judges a row the file repeats like the first of its kind', () => {
    const repeated = [...file, ...file];
    expect([...zoneRefusedRows(repeated, calendar([BERLIN]))].map(([index]) => index)).toEqual([
      1, 2, 6, 7,
    ]);
  });

  it('refuses nothing where the calendar takes every zone, stores none (K7) or is not known', () => {
    expect(zoneRefusedRows(file, calendar('all')).size).toBe(0);
    expect(zoneRefusedRows(file, calendar('none')).size).toBe(0);
    expect(zoneRefusedRows(file, undefined).size).toBe(0);
  });

  it('says the reason in the row, after the rest', () => {
    const refused = zoneRefusedRows(file, calendar([BERLIN], false));
    expect(importRowLabel(file[1], 'morgen', false, false, 'Arbeit', t, refused.get(1))).toBe(
      'New York, morgen, Zeitzone New York kann dieser Kalender nicht speichern',
    );
    expect(importRowLabel(file[2], 'morgen', true, false, 'Arbeit', t, refused.get(2))).toBe(
      'Flug, morgen, steht schon in „Arbeit“, Zeitzone New York kann dieser Kalender nicht speichern',
    );
    expect(
      importRowLabel(file[2], 'morgen', false, false, 'Arbeit', t, { reason: 'end_zone' }),
    ).toBe(
      'Flug, morgen, ein Ende in einer anderen Zeitzone als der Beginn kann dieser Kalender nicht speichern',
    );
  });

  it('names each refused row by its title and why, with the way out, never a count', () => {
    const refused = zoneRefusedRows(file, calendar([BERLIN]));
    // Another calendar first: a kept invitation's zones cannot be changed
    // in the editor (review round 1).
    expect(zoneRefusedSentence(file, refused, 'Arbeit', t)).toBe(
      '„Arbeit“ kann das nicht speichern: „New York“ (Zeitzone New York) und „Flug“ (Zeitzone New York). ' +
        'Abgewählt; um einen davon zu importieren, wähle einen anderen Kalender, oder öffne ihn im Editor und ändere dort die Zeitzone.',
    );
    // One the editor imported meanwhile is not named.
    expect(zoneRefusedSentence(file, refused, 'Arbeit', t, { imported: new Set([1]) })).toBe(
      '„Arbeit“ kann das nicht speichern: „Flug“ (Zeitzone New York). ' +
        'Abgewählt; um ihn zu importieren, wähle einen anderen Kalender, oder öffne ihn im Editor und ändere dort die Zeitzone.',
    );
    expect(
      zoneRefusedSentence(file, new Map([[2, { reason: 'end_zone' as const }]]), 'Handy', t, {
        after: true,
      }),
    ).toBe(
      'Nicht importiert, weil „Handy“ das nicht speichern kann: „Flug“ (Ende in einer anderen Zeitzone als der Beginn). ' +
        'Um ihn zu importieren, wähle einen anderen Kalender, oder öffne ihn im Editor und ändere dort die Zeitzone.',
    );
    expect(zoneRefusedSentence(file, refused, 'Arbeit', t, { imported: new Set([1, 2]) })).toBeNull();
    expect(zoneRefusedSentence(file, new Map(), 'Arbeit', t)).toBeNull();
  });

  it('names only the chosen rows where the import was to write them', () => {
    const refused = zoneRefusedRows(file, calendar([BERLIN]));
    // „Flug“ unchecked by the person, or as held: not left out for its zone.
    expect(zoneRefusedSentence(file, refused, 'Arbeit', t, { chosen: new Set([0, 1]), after: true })).toBe(
      'Nicht importiert, weil „Arbeit“ das nicht speichern kann: „New York“ (Zeitzone New York). ' +
        'Um ihn zu importieren, wähle einen anderen Kalender, oder öffne ihn im Editor und ändere dort die Zeitzone.',
    );
    expect(zoneRefusedSentence(file, refused, 'Arbeit', t, { chosen: new Set([0]), after: true })).toBeNull();
  });

  it('offers no copy of a held row the calendar cannot take', () => {
    const refused = zoneRefusedRows(file, calendar([BERLIN]));
    expect(heldSentence(file, new Set([1, 2]), 'Arbeit', t, refused)).toBe(
      'Schon in „Arbeit“: „New York“ und „Flug“. Abgewählt.',
    );
    // One that can be checked keeps the way to a copy; the others are named
    // apart (review round 2).
    expect(heldSentence(file, new Set([0, 1]), 'Arbeit', t, refused)).toBe(
      'Schon in „Arbeit“: „Berlin“. Abgewählt; wer einen anwählt, importiert ihn als Kopie. ' +
        'Auch schon dort und abgewählt: „New York“.',
    );
    expect(heldSentence(file, new Set([0, 1]), 'Arbeit', t)).toBe(
      'Schon in „Arbeit“: „Berlin“ und „New York“. Abgewählt; wer einen anwählt, importiert ihn als Kopie.',
    );
    expect(
      heldStatusSentence(
        file.map((e, i) => ({ ...e, uid: `u${i}` })),
        { status: 'known', held: new Set([2]) },
        'Arbeit',
        t,
        refused,
      ),
    ).toBe('Schon in „Arbeit“: „Flug“. Abgewählt.');
  });

  it('says it in English too', () => {
    const en = i18n.getFixedT('en');
    const refused = zoneRefusedRows(file, calendar([BERLIN]));
    expect(zoneRefusedSentence(file, refused, 'Work', en)).toBe(
      '“Work” cannot store these: “New York” (time zone New York) and “Flug” (time zone New York). ' +
        'Unchecked; to import one, choose another calendar, or open it in the editor and change its time zone there.',
    );
    expect(
      zoneRefusedSentence(file, new Map([[2, { reason: 'end_zone' as const }]]), 'Phone', en, {
        after: true,
      }),
    ).toBe(
      'Not imported, as “Phone” cannot store it: “Flug” (end in a different time zone from the start). ' +
        'To import it, choose another calendar, or open it in the editor and change its time zone there.',
    );
    expect(heldSentence(file, new Set([1]), 'Work', en, refused)).toBe('Already in “Work”: “New York”. Unchecked.');
    expect(heldSentence(file, new Set([0, 2]), 'Work', en, refused)).toBe(
      'Already in “Work”: “Berlin”. Unchecked; check one to import it as a copy. Also already there and unchecked: “Flug”.',
    );
    expect(importRowLabel(file[1], 'tomorrow', false, false, 'Work', en, refused.get(1))).toBe(
      'New York, tomorrow, this calendar cannot store the time zone New York',
    );
  });

  it("writes the core's zones, none for a row with times where the calendar stores none (K7)", () => {
    const into = { kind: 'new' } as const;
    expect(importedCreate(file[2], into, calendar('all'), false)).toMatchObject({
      tzid: BERLIN,
      end_tzid: NEW_YORK,
    });
    expect(importedCreate(file[1], into, calendar('none'), false)).toMatchObject({
      tzid: null,
      end_tzid: null,
    });
    // All-day keeps what it carries (46a, 47a).
    expect(importedCreate(file[3], into, calendar('none'), false)).toMatchObject({
      tzid: NEW_YORK,
      end_tzid: NEW_YORK,
    });
    expect(importedCreate(file[4], into, calendar([BERLIN]), false)).toMatchObject({
      tzid: null,
      end_tzid: null,
    });
  });

  it('throws for a row the calendar cannot take, and names it among the failed', () => {
    let thrown: unknown;
    try {
      importedCreate(file[1], { kind: 'new' }, calendar([BERLIN]), false);
    } catch (err) {
      thrown = err;
    }
    expect(thrown).toBeInstanceOf(IntoCalendarRefusedError);
    expect(partlyImportedSentence([{ title: 'New York', err: thrown }], 1, 2, 'Arbeit', t)).toBe(
      '1 von 2 Terminen in „Arbeit“ importiert. Nicht importiert: „New York“ – Zeitzone New York kann dieser Kalender nicht speichern.',
    );
  });
});

describe('importedNotice', () => {
  const failed = [{ title: 'Budget', err: coreError(Facts.busy()) }];
  const notImported = 'Nicht importiert, weil „Arbeit“ das nicht speichern kann: „Messe“ (Zeitzone New York).';
  it('lets the list close where everything chosen arrived and nothing is left', () => {
    expect(
      importedNotice({ failed: [], standing: [], done: 2, count: 2, calendar: 'Arbeit', notImported: null }, t),
    ).toBeNull();
  });
  it('names the refused rows after what arrived, and after what did not (K3)', () => {
    expect(
      importedNotice({ failed: [], standing: [], done: 2, count: 2, calendar: 'Arbeit', notImported }, t),
    ).toBe(`2 Termine in „Arbeit“ importiert. ${notImported}`);
    expect(importedNotice({ failed, standing: [], done: 1, count: 2, calendar: 'Arbeit', notImported }, t)).toBe(
      `${partlyImportedSentence(failed, 1, 2, 'Arbeit', t)} ${notImported}`,
    );
    expect(importedNotice({ failed, standing: [], done: 1, count: 2, calendar: 'Arbeit', notImported: null }, t)).toBe(
      partlyImportedSentence(failed, 1, 2, 'Arbeit', t),
    );
  });
});

// The one question before an import writes (Toni, 2026-11-30): every reason
// in one sentence each, then one question; nothing where nothing surprises.
describe('importConfirmation', () => {
  const event = (title: string, uid: string | null = null) =>
    ({ title, uid, organizer: 'erika@example.org' }) as unknown as Parameters<
      typeof importConfirmation
    >[0]['events'][number];
  const events = [event('Chorprobe', 'a'), event('Projektbesprechung', 'b'), event('Sommerfest', 'c')];
  const into = (index: number) =>
    (index === 1 ? { kind: 'set-aside' } : { kind: 'new' }) as ReturnType<
      Parameters<typeof importConfirmation>[0]['into']
    >;

  it('names the invitations set aside and the copies, by title, in one question', () => {
    const q = importConfirmation(
      {
        events,
        rows: [0, 1, 2],
        into,
        held: { status: 'known', held: new Set([0, 2]) },
        calendar: 'Privat',
        surface: 'list',
      },
      t,
    );
    expect(q?.title).toBe('Termine importieren?');
    expect(q?.message).toBe(
      '„Privat“ kann Organisator und Teilnehmer einer Einladung nicht übernehmen, ohne dass jemand benachrichtigt wird: „Projektbesprechung“ wird dein eigener Termin, ohne Teilnehmer. ' +
        '„Chorprobe“ und „Sommerfest“ stehen schon in „Privat“ und werden als Kopien importiert. Trotzdem importieren?',
    );
  });

  it('says a calendar that cannot tell, only where a row written has a UID', () => {
    const unknowable = (rows: number[], list = events) =>
      importConfirmation(
        { events: list, rows, into: () => ({ kind: 'new' }), held: { status: 'unknowable' }, calendar: 'Google', surface: 'list' },
        t,
      );
    expect(unknowable([0])?.message).toMatch(/behält die Kennung einer Datei nicht.*Was schon dort steht, käme doppelt\. Trotzdem importieren\?$/);
    expect(unknowable([0], [event('Ohne', null)])).toBeNull();
  });

  it('asks nothing for an invitation the calendar keeps, which keeps its UID (review round 1)', () => {
    // Google keeps no file's UID on an ordinary create, but imports an
    // invitation it keeps by its UID and refuses a second one.
    const kept = (status: 'unknowable' | 'failed') =>
      importConfirmation(
        {
          events,
          rows: [0],
          into: () => ({ kind: 'invitation', tentative: false }),
          held: { status },
          calendar: 'Google',
          surface: 'editor',
        },
        t,
      );
    expect(kept('unknowable')).toBeNull();
    expect(kept('failed')).toBeNull();
  });

  it('says after a failed check that what is there might come twice, not that it would', () => {
    const q = importConfirmation(
      { events, rows: [0], into: () => ({ kind: 'new' }), held: { status: 'failed' }, calendar: 'Arbeit', surface: 'list' },
      t,
    );
    expect(q?.message).toBe(
      'Aperio konnte nicht prüfen, was davon schon in „Arbeit“ steht. ' +
        'Was schon dort steht, käme womöglich doppelt. Trotzdem importieren?',
    );
  });

  it('titles the list question for one appointment in the singular (review round 3)', () => {
    const q = importConfirmation(
      { events, rows: [0], into, held: { status: 'known', held: new Set([0]) }, calendar: 'Privat', surface: 'list' },
      t,
    );
    expect(q?.title).toBe('Termin importieren?');
  });

  it('asks nothing where nothing surprises', () => {
    expect(
      importConfirmation(
        { events, rows: [0], into: () => ({ kind: 'new' }), held: { status: 'known', held: new Set() }, calendar: 'Privat', surface: 'list' },
        t,
      ),
    ).toBeNull();
  });

  it('joins with the save question into one, under its own title', () => {
    const imported = importConfirmation(
      { events, rows: [0], into: () => ({ kind: 'new' }), held: { status: 'known', held: new Set([0]) }, calendar: 'Privat', surface: 'editor' },
      t,
    );
    const save = { title: 'S', message: 'r. a', confirm: 'c', reasons: ['Ein Grund.'], ask: 'a', zone: true };
    const both = oneQuestion(imported, save);
    expect(both?.title).toBe('Termin anlegen?');
    expect(both?.message).toBe(
      'Dieser Termin steht schon in „Privat“. Anlegen legt eine Kopie an. Ein Grund. Trotzdem anlegen?',
    );
    expect(both?.zone).toBe(true);
    expect(oneQuestion(null, null)).toBeNull();
  });
});
