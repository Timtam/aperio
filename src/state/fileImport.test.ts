import { describe, expect, it } from 'vitest';
import {
  importConfirmation,
  oneQuestion,
  alreadyHeld,
  heldSentence,
  heldStatusSentence,
  importedCreate,
  importEditorPeople,
  importFailureSentence,
  importInto,
  importIntoSentence,
  importOwner,
  importPeople,
  importRowLabel,
  importSpan,
  importWhen,
  invitationListSentence,
  partlyImportedSentence,
  rechosenForHeld,
  skippedSentence,
  type ImportedEvent,
} from '@aperio/shared';

import i18n from '../i18n';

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
    const said = (err: unknown) => importFailureSentence('a.ics', err, t);
    expect(said({ code: 'unsupported', message: 'no import format reads a.ics' })).toBe(
      '„a.ics“ ließ sich nicht importieren: Aperio kann Dateien dieser Art nicht importieren.',
    );
    expect(said({ code: 'invalid_input', message: 'import-too-large: a.ics is 30 bytes' })).toBe(
      '„a.ics“ ließ sich nicht importieren: Die Datei ist größer als 25 MB.',
    );
    expect(said({ code: 'invalid_input', message: 'the file holds no calendar' })).toBe(
      '„a.ics“ ließ sich nicht importieren: Die Datei ist keine Kalenderdatei oder beschädigt. ' +
        'Einzelheiten stehen im Protokoll.',
    );
    expect(said({ code: 'internal', message: 'could not open a.ics' })).toBe(
      '„a.ics“ ließ sich nicht importieren: Die Datei ließ sich nicht öffnen. Einzelheiten ' +
        'stehen im Protokoll.',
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
    // As the host hands it over: CalDAV's 412, a conflict, with the token.
    const taken = { code: 'conflict', message: 'uid-taken: jf-1@example.org' };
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
      `1 von 3 Terminen in „Arbeit“ importiert. Nicht importiert: „Jour fixe“ (${t(
        'dialogs.event.writeError.reason.uidTaken',
        { detail: 'jf-1@example.org' },
      )}) und „Budget“ (${t('dialogs.event.writeError.reason.changedOnServer')}).`,
    );
    expect(partlyImportedSentence([{ title: 'A', err: taken }], 0, 1, 'Arbeit', t)).toMatch(
      /^0 von 1 Termin in „Arbeit“ importiert\./,
    );
  });

  it('ends a busy one with "try again later" (decision 272)', () => {
    // Review round 15 of #128: the list embedded the busy reason alone.
    const busy = { code: 'forbidden', message: 'provider-busy: http-429' };
    expect(partlyImportedSentence([{ title: 'Budget', err: busy }], 1, 2, 'Arbeit', t)).toBe(
      `1 von 2 Terminen in „Arbeit“ importiert. Nicht importiert: „Budget“ (${t(
        'dialogs.event.writeError.reason.providerBusy',
      )}). ${t('common.tryAgainLater')}`,
    );
  });

  it('names one that stands in part apart, and offers no try again for it', () => {
    // Review round 15 of #128: a create that landed and failed later read as
    // "not imported", and the list offered it again.
    const inPart = { code: 'network', message: 'partly-saved: reply' };
    const sentence = partlyImportedSentence([], 1, 2, 'Arbeit', t, [
      { title: 'Jour fixe', err: inPart },
    ]);
    expect(sentence).toBe(
      `1 von 2 Terminen ganz in „Arbeit“ importiert. Vielleicht nicht ganz angekommen, prüfe ` +
        `ihn im Kalender: „Jour fixe“ (${t('dialogs.event.writeError.reason.partlySaved')}).`,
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
    const create = importedCreate(entry, { kind: 'invitation', tentative: false }, 'cal-1', false);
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
    const create = importedCreate(withAlarm, { kind: 'set-aside' }, 'cal-1', true);
    expect(create.uid_to_keep).toBeNull();
    expect(create.use_calendar_defaults).toBe(false);
    expect(create.attendees).toEqual([]);
    expect(create.keeps_invitation).toBe(false);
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
