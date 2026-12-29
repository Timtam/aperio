import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Calendar, FileImport, ImportedEvent } from '../api/types';
import i18n from '../i18n';
import { Facts, coreError } from '../testing/coreErrors';
import { storedSettings } from '../testing/settings';

const t = (key: string, values?: Record<string, unknown>) => i18n.t(key, values);

/**
 * The import dialog (DESIGN-file-import.md): a file of several appointments
 * as a list, each to open in the editor or all chosen ones written to one
 * calendar, one after another; a file with nothing to import, or one that
 * failed, as a sentence.
 */

const failTitles = vi.hoisted(() => ({ current: new Set<string>() }));
/** Creates that land and then fail at a later step: they stand in part. */
const inPartTitles = vi.hoisted(() => ({ current: new Set<string>() }));
/** Creates whose answer was lost: they may stand. */
const lostTitles = vi.hoisted(() => ({ current: new Set<string>() }));
/** Creates held open until the test lets them go: a list that is writing. */
const heldCreates = vi.hoisted(() => ({ on: false, release: [] as Array<() => void> }));
/** What each calendar holds when asked (`get_events`): rows, a failure, or an
 *  answer that does not come. */
const calendarRows = vi.hoisted(() => ({
  current: {} as Record<string, Array<{ ical_uid?: string }> | 'fail' | 'pending'>,
}));
/** The account's address in each calendar (`calendar_current_user_email`). */
const ownAddress = vi.hoisted(() => ({
  current: {} as Record<string, string | null | 'pending'>,
}));
const invokeMock = vi.hoisted(() =>
  vi.fn((command: string, payload?: unknown) => {
    if (command === 'get_events') {
      const { calendar_id } = payload as { calendar_id: string };
      const rows = calendarRows.current[calendar_id] ?? [];
      if (rows === 'fail') return Promise.reject({ code: 'network', message: 'offline' });
      if (rows === 'pending') return new Promise(() => {});
      return Promise.resolve(rows);
    }
    if (command === 'create_event') {
      const request = (payload as { request: { title: string } }).request;
      if (failTitles.current.has(request.title)) {
        return Promise.reject(coreError(Facts.busy()));
      }
      if (inPartTitles.current.has(request.title)) {
        return Promise.reject(coreError(Facts.partlySaved('reply', Facts.busy())));
      }
      if (lostTitles.current.has(request.title)) {
        return Promise.reject({ code: 'network', message: 'connection reset' });
      }
      if (heldCreates.on) {
        return new Promise((resolve) =>
          heldCreates.release.push(() => resolve({ ...request, id: `id-${request.title}` })),
        );
      }
      return Promise.resolve({ ...request, id: `id-${request.title}` });
    }
    return Promise.resolve([]);
  }),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS = [
  { id: 'cal-home', name: 'Privat', read_only: false, account_id: 'local', keeps_uid: true },
  { id: 'cal-work', name: 'Arbeit', read_only: false, account_id: 'local', keeps_uid: true },
] as unknown as Calendar[];
const STORE = {
  calendars: CALENDARS,
  selectedCalendarIds: new Set(['cal-home', 'cal-work']) as ReadonlySet<string>,
};
const openEventDialog = vi.fn();
const invalidateData = vi.fn();
const announce = vi.fn();
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ openEventDialog, invalidateData }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
// Its own answers per test: the real one keeps them for the page's life.
vi.mock('../state/currentUserEmail', () => ({
  resolveCalendarUserEmail: (calendarId: string) =>
    ownAddress.current[calendarId] === 'pending'
      ? new Promise(() => {})
      : Promise.resolve(ownAddress.current[calendarId] ?? null),
}));

beforeEach(() => storedSettings());
afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  openEventDialog.mockClear();
  invalidateData.mockClear();
  announce.mockClear();
  failTitles.current = new Set();
  inPartTitles.current = new Set();
  lostTitles.current = new Set();
  heldCreates.on = false;
  heldCreates.release = [];
  STORE.selectedCalendarIds = new Set(['cal-home', 'cal-work']);
  STORE.calendars = CALENDARS;
  calendarRows.current = {};
  ownAddress.current = {};
  for (const calendar of CALENDARS) {
    delete (calendar as { invitation_import?: string }).invitation_import;
    delete (calendar as { recurrence_capabilities?: unknown }).recurrence_capabilities;
    delete (calendar as { reminder_capabilities?: unknown }).reminder_capabilities;
    delete (calendar as { time_zones?: unknown }).time_zones;
    delete (calendar as { end_zone?: unknown }).end_zone;
    (calendar as { keeps_uid?: boolean }).keeps_uid = true;
  }
  localStorage.clear();
});

const event = (title: string, extra: Partial<ImportedEvent> = {}): ImportedEvent => ({
  title,
  start: '2026-11-18T13:00:00Z',
  end: '2026-11-18T14:00:00Z',
  all_day: false,
  reminders: [],
  attendees: [],
  ...extra,
});

const READ: FileImport = {
  events: [
    event('Chorprobe'),
    event('Projektbesprechung', {
      organizer: 'erika@example.org',
      attendees: ['Max <max@example.org>'],
    }),
  ],
  skipped: [{ kind: 'task', title: 'Geschenke besorgen' }],
  replies: [],
};

async function open(outcome: { read: FileImport } | { failed: unknown }, onClose = vi.fn()) {
  // A read of its own, as every file read is: the list keeps its progress by
  // the read, and the cases here share their files.
  const fresh = 'read' in outcome ? { read: structuredClone(outcome.read) } : outcome;
  await openSame(fresh, onClose);
  return onClose;
}

/** Open the list on exactly this outcome, as the dialog stack does when it
 *  shows a frame again. */
async function openSame(outcome: { read: FileImport } | { failed: unknown }, onClose = vi.fn()) {
  const { ImportDialog } = await import('./ImportDialog');
  render(<ImportDialog isOpen onClose={onClose} fileName="export.ics" outcome={outcome} />);
  // The calendar's answers (the account's address, what it holds) land inside
  // act, as a person would see them after a moment; a pending one stays out.
  await act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
  return onClose;
}

function createRequests(): Array<Record<string, unknown>> {
  return invokeMock.mock.calls
    .filter(([command]) => command === 'create_event')
    .map(([, payload]) => (payload as { request: Record<string, unknown> }).request);
}

/** The list's question, by its title for one appointment or several. */
const LIST_QUESTION = /^Termine? importieren\?$/;

/** Press the import button and, where the import asks first (someone
 *  else's invitations set aside, copies, a calendar that cannot tell; Toni,
 *  2026-11-30), answer yes. */
function pressImport(name: string) {
  fireEvent.click(screen.getByRole('button', { name }));
  const question = screen.queryByRole('dialog', { name: LIST_QUESTION });
  if (question) fireEvent.click(within(question).getByRole('button', { name: 'Importieren' }));
}

/** Press the import button until it asks — once whose the invitation is and
 *  what the calendar holds are known — and answer yes; the question's text,
 *  for the test to read. */
async function importAsked(name: string): Promise<string> {
  await waitFor(() => {
    if (!screen.queryByRole('dialog', { name: LIST_QUESTION })) {
      fireEvent.click(screen.getByRole('button', { name }));
    }
    expect(screen.getByRole('dialog', { name: LIST_QUESTION })).toBeTruthy();
  });
  const question = screen.getByRole('dialog', { name: LIST_QUESTION });
  const text = question.textContent ?? '';
  fireEvent.click(within(question).getByRole('button', { name: 'Importieren' }));
  return text;
}

describe('ImportDialog → several appointments', () => {
  it('says what the file holds and what it leaves out, first', async () => {
    await open({ read: READ });
    expect(
      await screen.findByText(
        // That an invitation becomes the person's own is asked on import.
        'In „export.ics“ stehen 2 Termine. Nicht übernommen: die Aufgabe „Geschenke besorgen“.',
      ),
    ).toBeTruthy();
    expect(screen.getAllByRole('checkbox')).toHaveLength(2);
  });

  it('writes the chosen ones to the chosen calendar, an invitation without its people', async () => {
    const onClose = await open({ read: READ });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    // Whose the invitation is decides what it keeps: asked before writing.
    expect(await importAsked('2 Termine importieren')).toMatch(
      /„Arbeit“ kann Organisator und Teilnehmer einer Einladung nicht übernehmen, ohne dass jemand benachrichtigt wird: „Projektbesprechung“ wird dein eigener Termin, ohne Teilnehmer\. Trotzdem importieren\?/,
    );
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    const requests = createRequests();
    expect(requests.map((r) => r.title)).toEqual(['Chorprobe', 'Projektbesprechung']);
    expect(requests.every((r) => r.calendar_id === 'cal-work')).toBe(true);
    expect(requests[1].attendees).toEqual([]);
    expect(requests[1].organizer).toBeNull();
    expect(requests[1].keeps_invitation).toBe(false);
    expect(requests.every((r) => r.send_invitations === false)).toBe(true);
    expect(announce).toHaveBeenCalledWith('2 Termine in „Arbeit“ importiert.');
    expect(invalidateData).toHaveBeenCalled();
  });

  it("keeps each appointment's UID from the file, so importing it again finds it", async () => {
    await open({
      read: {
        events: [event('Chorprobe', { uid: 'chor-1@example.org' }), event('Ohne Kennung')],
        skipped: [],
        replies: [],
      },
    });
    // Which ones are there already decides which keep their UID.
    expect(await screen.findByText('Nichts davon steht schon in „Privat“.')).toBeTruthy();
    pressImport('2 Termine importieren');
    await waitFor(() => expect(createRequests()).toHaveLength(2));
    expect(createRequests().map((r) => r.uid_to_keep)).toEqual(['chor-1@example.org', null]);
  });

  it('leaves out what was unchecked', async () => {
    await open({ read: READ });
    fireEvent.click(screen.getByRole('checkbox', { name: /Chorprobe/ }));
    pressImport('1 Termin importieren');
    await waitFor(() => expect(createRequests()).toHaveLength(1));
    expect(createRequests()[0].title).toBe('Projektbesprechung');
  });

  it('says which did not arrive and keeps the rest marked', async () => {
    failTitles.current = new Set(['Projektbesprechung']);
    const onClose = await open({ read: READ });
    await importAsked('2 Termine importieren');
    expect(
      // Each one that did not arrive with its own reason, a busy provider in
      // its own words and asked to wait (decisions 270, 272); nothing after
      // that would say nothing was created.
      await screen.findByText(
        '1 von 2 Terminen in „Privat“ importiert. Nicht importiert: „Projektbesprechung“ ' +
          '– der Anbieter ist gerade ausgelastet. Versuche es später noch einmal.',
      ),
    ).toBeTruthy();
    expect(onClose).not.toHaveBeenCalled();
    // The one that arrived is marked and no longer offered; the button now
    // offers the one left.
    expect(screen.getAllByRole('checkbox')).toHaveLength(1);
    expect(screen.getByText(/Chorprobe, .*, importiert/)).toBeTruthy();
    expect(screen.getByRole('button', { name: '1 Termin importieren' })).toBeTruthy();
  });

  it('marks one that stands in part and does not offer it again', async () => {
    // Review round 15 of #128: it read as not imported and stayed checked,
    // so the next press made it twice.
    inPartTitles.current = new Set(['Projektbesprechung']);
    const onClose = await open({ read: READ });
    await importAsked('2 Termine importieren');
    expect(
      await screen.findByText(
        /^1 von 2 Terminen ganz in „Privat“ importiert\. Vielleicht nicht ganz angekommen, prüfe ihn im Kalender: „Projektbesprechung“/,
      ),
    ).toBeTruthy();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.queryAllByRole('checkbox')).toHaveLength(0);
    expect(screen.getByText(/Projektbesprechung, .*, vielleicht nicht ganz importiert/)).toBeTruthy();
  });

  it('does not offer again one whose answer was lost', async () => {
    // Review round 16 of #128: a create that may have landed read as not
    // imported and stayed checked.
    lostTitles.current = new Set(['Projektbesprechung']);
    await open({ read: READ });
    await importAsked('2 Termine importieren');
    expect(await screen.findByText(/Vielleicht nicht ganz angekommen/)).toBeTruthy();
    expect(screen.queryAllByRole('checkbox')).toHaveLength(0);
  });

  it('opens one in the editor, as it stands, and marks it once created', async () => {
    await open({ read: READ });
    fireEvent.click(screen.getByRole('button', { name: '„Projektbesprechung“ im Editor öffnen' }));
    expect(openEventDialog).toHaveBeenCalledTimes(1);
    const [, options] = openEventDialog.mock.calls[0];
    expect(options.calendarId).toBe('cal-home');
    // As the file has it: the editor decides what the calendar keeps (I6).
    expect(options.importFrom.title).toBe('Projektbesprechung');
    expect(options.importFrom.attendees).toEqual(['Max <max@example.org>']);
    expect(options.importFrom.organizer).toBe('erika@example.org');
    expect(options.importNote).toBeNull();
    act(() => options.onImported());
    expect(screen.getByText(/Projektbesprechung, .*, importiert/)).toBeTruthy();
  });

  it('keeps what it did while the editor sits on top of it', async () => {
    // The dialog stack shows only its top frame: "Edit …" unmounts the list,
    // and it comes back on the same read when the editor closes.
    const outcome = { read: structuredClone(READ) };
    await openSame(outcome);
    fireEvent.click(screen.getByRole('checkbox', { name: /^Chorprobe, / }));
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    fireEvent.click(screen.getByRole('button', { name: '„Projektbesprechung“ im Editor öffnen' }));
    const [, options] = openEventDialog.mock.calls[0];
    cleanup();
    act(() => options.onImported());

    await openSame(outcome);
    expect(screen.getByText(/Projektbesprechung, .*, importiert/)).toBeTruthy();
    expect((screen.getByRole('checkbox', { name: /^Chorprobe, / }) as HTMLInputElement).checked).toBe(
      false,
    );
    expect((screen.getByLabelText('In Kalender') as HTMLSelectElement).value).toBe('cal-work');
    // Nothing left to import: the one created is not written again, the one
    // unchecked stays out.
    pressImport('0 Termine importieren');
    expect(await screen.findByText('Kein Termin ausgewählt.')).toBeTruthy();
    expect(createRequests()).toEqual([]);
  });

  it('marks an arrived row as a stop of its own', async () => {
    await open({ read: READ });
    fireEvent.click(screen.getByRole('button', { name: '„Projektbesprechung“ im Editor öffnen' }));
    const [, options] = openEventDialog.mock.calls[0];
    act(() => options.onImported());
    const done = screen.getByText(/Projektbesprechung, .*, importiert/);
    expect(done.getAttribute('tabindex')).toBe('0');
  });

  it('holds the "please wait" dialog over every series it writes in steps', async () => {
    // Review round 16 of #128: it opened and closed again for each series,
    // and focus went back to the button between them.
    (CALENDARS[0] as { recurrence_capabilities?: unknown }).recurrence_capabilities = {
      deletions_in_steps: true,
    };
    heldCreates.on = true;
    const series = (title: string) =>
      event(title, {
        recurrence: {
          rrule: 'FREQ=WEEKLY',
          exceptions: ['2026-11-25T13:00:00Z'],
        } as ImportedEvent['recurrence'],
      });
    await open({
      read: { events: [series('Jour fixe'), series('Chor')], skipped: [], replies: [] },
    });
    pressImport('2 Termine importieren');
    const waiting = () => screen.queryByRole('dialog', { name: /Vorgang läuft/ });
    await waitFor(() => expect(waiting()).toBeTruthy());
    const opened = waiting();
    await act(async () => {
      heldCreates.release.shift()?.();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    await waitFor(() => expect(createRequests()).toHaveLength(2));
    // The same dialog, never closed between the two.
    expect(waiting()).toBe(opened);
    await act(async () => {
      heldCreates.release.shift()?.();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    await waitFor(() => expect(waiting()).toBeNull());
  });

  it('writes someone else’s series at once where the calendar keeps it as theirs', async () => {
    // Review round 21 of #128: Exchange and Google take such an invitation
    // with its deletions; nothing is removed one occurrence at a time. The
    // account's address is known, so it is surely someone else's.
    ownAddress.current = { 'cal-home': 'me@example.org' };
    (CALENDARS[0] as { recurrence_capabilities?: unknown }).recurrence_capabilities = {
      deletions_in_steps: true,
    };
    (CALENDARS[0] as { invitation_import?: string }).invitation_import = 'kept';
    heldCreates.on = true;
    const invitation = event('Jour fixe', {
      organizer: 'erika@example.org',
      attendees: ['Max <max@example.org>'],
      recurrence: {
        rrule: 'FREQ=WEEKLY',
        exceptions: ['2026-11-25T13:00:00Z'],
      } as ImportedEvent['recurrence'],
    });
    await open({ read: { events: [invitation], skipped: [], replies: [] } });
    const button = await screen.findByRole('button', { name: '1 Termin importieren' });
    await waitFor(() => expect(button.getAttribute('aria-disabled')).not.toBe('true'));
    fireEvent.click(button);
    await waitFor(() => expect(createRequests()).toHaveLength(1));
    expect(createRequests()[0].keeps_invitation).toBe(true);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(screen.queryByRole('dialog', { name: /Vorgang läuft/ })).toBeNull();
    await act(async () => {
      heldCreates.release.shift()?.();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
  });

  it('waits for a series read as someone else’s where the account’s address did not read', async () => {
    // Review round 22 of #128: it may be the account's own, which Google, asking
    // for itself, writes in steps.
    (CALENDARS[0] as { recurrence_capabilities?: unknown }).recurrence_capabilities = {
      deletions_in_steps: true,
    };
    (CALENDARS[0] as { invitation_import?: string }).invitation_import = 'kept';
    heldCreates.on = true;
    const invitation = event('Jour fixe', {
      organizer: 'erika@example.org',
      attendees: ['Max <max@example.org>'],
      recurrence: {
        rrule: 'FREQ=WEEKLY',
        exceptions: ['2026-11-25T13:00:00Z'],
      } as ImportedEvent['recurrence'],
    });
    await open({ read: { events: [invitation], skipped: [], replies: [] } });
    const button = await screen.findByRole('button', { name: '1 Termin importieren' });
    await waitFor(() => expect(button.getAttribute('aria-disabled')).not.toBe('true'));
    fireEvent.click(button);
    await waitFor(() => expect(createRequests()).toHaveLength(1));
    expect(createRequests()[0].keeps_invitation).toBe(true);
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: /Vorgang läuft/ })).toBeTruthy(),
    );
    await act(async () => {
      heldCreates.release.shift()?.();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
  });

  it('holds the calendar and the rows while it writes', async () => {
    heldCreates.on = true;
    await open({ read: READ });
    pressImport('2 Termine importieren');
    await waitFor(() => expect(createRequests()).toHaveLength(1));
    const picker = screen.getByLabelText('In Kalender') as HTMLSelectElement;
    expect(picker.getAttribute('aria-disabled')).toBe('true');
    fireEvent.change(picker, { target: { value: 'cal-work' } });
    expect(picker.value).toBe('cal-home');
    const row = screen.getByRole('checkbox', { name: /^Projektbesprechung, / }) as HTMLInputElement;
    expect(row.getAttribute('aria-disabled')).toBe('true');
    fireEvent.click(row);
    expect(row.checked).toBe(true);
    await act(async () => {
      while (heldCreates.release.length > 0) heldCreates.release.shift()?.();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    await waitFor(() => expect(createRequests()).toHaveLength(2));
    await act(async () => {
      while (heldCreates.release.length > 0) heldCreates.release.shift()?.();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
  });

  it('says there is no calendar to write to, and writes nothing', async () => {
    await storedSettings({ showHiddenCalendarTargets: false });
    STORE.selectedCalendarIds = new Set();
    await open({ read: READ });
    expect(screen.queryByText(/„“/)).toBeNull();
    pressImport('2 Termine importieren');
    expect(
      await screen.findByText('Es gibt keinen Kalender, in den Aperio Termine schreiben kann.'),
    ).toBeTruthy();
    expect(createRequests()).toEqual([]);
  });

  it('focuses and says the same notice again for a second press', async () => {
    await open({ read: READ });
    for (const row of screen.getAllByRole('checkbox')) fireEvent.click(row);
    const button = screen.getByRole('button', { name: '0 Termine importieren' });
    fireEvent.click(button);
    const first = await screen.findByText('Kein Termin ausgewählt.');
    expect(document.activeElement).toBe(first);
    button.focus();
    fireEvent.click(button);
    const second = await screen.findByText('Kein Termin ausgewählt.');
    await waitFor(() => expect(document.activeElement).toBe(second));
  });
});

describe('ImportDialog → what the calendar holds already (I4)', () => {
  const HELD_READ: FileImport = {
    events: [
      event('Chorprobe', { uid: 'chor-1@example.org' }),
      event('Kassenprüfung', { uid: 'kasse-1@example.org' }),
    ],
    skipped: [],
    replies: [],
  };

  it('unchecks and names what is there, and imports it as a copy when checked', async () => {
    calendarRows.current = { 'cal-home': [{ ical_uid: 'chor-1@example.org' }] };
    await open({ read: HELD_READ });
    const held = await screen.findByRole('checkbox', {
      name: /^Chorprobe, .*, steht schon in „Privat“$/,
    });
    expect((held as HTMLInputElement).checked).toBe(false);
    const sentence =
      'Schon in „Privat“: „Chorprobe“. Abgewählt; wer einen anwählt, importiert ihn als Kopie.';
    expect(screen.getByText(sentence)).toBeTruthy();
    expect(announce).toHaveBeenCalledWith(sentence);

    fireEvent.click(held);
    expect(
      screen.getByRole('checkbox', {
        name: /^Chorprobe, .*, steht schon in „Privat“, wird als Kopie importiert$/,
      }),
    ).toBeTruthy();
    pressImport('2 Termine importieren');
    await waitFor(() => expect(createRequests()).toHaveLength(2));
    expect(createRequests().map((r) => [r.title, r.uid_to_keep])).toEqual([
      ['Chorprobe', null],
      ['Kassenprüfung', 'kasse-1@example.org'],
    ]);
  });

  it('keeps a held row checked as a copy when the list comes back from the editor', async () => {
    calendarRows.current = { 'cal-home': [{ ical_uid: 'chor-1@example.org' }] };
    const outcome = { read: structuredClone(HELD_READ) };
    await openSame(outcome);
    const held = await screen.findByRole('checkbox', {
      name: /^Chorprobe, .*, steht schon in „Privat“$/,
    });
    fireEvent.click(held);
    fireEvent.click(screen.getByRole('button', { name: '„Kassenprüfung“ im Editor öffnen' }));
    cleanup();
    // The same answer comes again on the way back: taken once, it does not
    // uncheck what the person checked since.
    await openSame(outcome);
    const again = await screen.findByRole('checkbox', {
      name: /^Chorprobe, .*, steht schon in „Privat“, wird als Kopie importiert$/,
    });
    expect((again as HTMLInputElement).checked).toBe(true);
  });

  it('asks nothing of a calendar that keeps no file’s identity, and says so', async () => {
    (CALENDARS[0] as { keeps_uid?: boolean }).keeps_uid = false;
    await open({ read: HELD_READ });
    expect(
      await screen.findByText(
        '„Privat“ behält die Kennung einer Datei nicht: Aperio kann dort nicht erkennen, was ' +
          'davon schon da ist.',
      ),
    ).toBeTruthy();
    expect(invokeMock.mock.calls.some(([command]) => command === 'get_events')).toBe(false);
    // Nothing waits for an answer that never comes: the import goes on.
    pressImport('2 Termine importieren');
    await waitFor(() => expect(createRequests()).toHaveLength(2));
  });

  it('checks rows again and says so when the calendar chosen cannot tell', async () => {
    calendarRows.current = { 'cal-home': [{ ical_uid: 'chor-1@example.org' }] };
    (CALENDARS[1] as { keeps_uid?: boolean }).keeps_uid = false;
    await open({ read: HELD_READ });
    const chor = await screen.findByRole('checkbox', {
      name: /^Chorprobe, .*, steht schon in „Privat“$/,
    });
    expect((chor as HTMLInputElement).checked).toBe(false);
    announce.mockClear();
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    const again = await screen.findByRole('checkbox', { name: /^Chorprobe, [^,]*, [^,]*$/ });
    expect((again as HTMLInputElement).checked).toBe(true);
    expect(announce).toHaveBeenCalledWith(
      '„Arbeit“ behält die Kennung einer Datei nicht: Aperio kann dort nicht erkennen, was ' +
        'davon schon da ist.',
    );
  });

  it('checks a row again in a calendar that does not hold it', async () => {
    calendarRows.current = {
      'cal-home': [{ ical_uid: 'chor-1@example.org' }],
      'cal-work': [{ ical_uid: 'kasse-1@example.org' }],
    };
    await open({ read: HELD_READ });
    await screen.findByRole('checkbox', { name: /^Chorprobe, .*, steht schon in „Privat“$/ });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    const kasse = await screen.findByRole('checkbox', {
      name: /^Kassenprüfung, .*, steht schon in „Arbeit“$/,
    });
    expect((kasse as HTMLInputElement).checked).toBe(false);
    const chor = screen.getByRole('checkbox', { name: /^Chorprobe, [^,]*, [^,]*$/ });
    expect((chor as HTMLInputElement).checked).toBe(true);
  });

  it('never lets an answer about one calendar stand for another', async () => {
    calendarRows.current = {
      'cal-home': [{ ical_uid: 'chor-1@example.org' }],
      'cal-work': 'pending',
    };
    await open({ read: HELD_READ });
    await screen.findByRole('checkbox', { name: /^Chorprobe, .*, steht schon in „Privat“$/ });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    expect(await screen.findByText('Aperio prüft, was davon schon in „Arbeit“ steht …')).toBeTruthy();
    expect(screen.queryByText(/steht schon in „Arbeit“/)).toBeNull();
  });

  it('says when it could not ask, and keeps every UID', async () => {
    calendarRows.current = { 'cal-home': 'fail' };
    await open({ read: HELD_READ });
    const failed = 'Aperio konnte nicht prüfen, was davon schon in „Privat“ steht.';
    expect(await screen.findByText(failed)).toBeTruthy();
    expect(announce).toHaveBeenCalledWith(failed);
    pressImport('2 Termine importieren');
    await waitFor(() => expect(createRequests()).toHaveLength(2));
    expect(createRequests().map((r) => r.uid_to_keep)).toEqual([
      'chor-1@example.org',
      'kasse-1@example.org',
    ]);
  });

  it('imports nothing while it still asks', async () => {
    calendarRows.current = { 'cal-home': 'pending' };
    await open({ read: HELD_READ });
    pressImport('2 Termine importieren');
    expect(
      await screen.findByText(
        'Aperio prüft noch, was davon schon in „Privat“ steht. Versuche es gleich noch einmal.',
      ),
    ).toBeTruthy();
    expect(createRequests()).toHaveLength(0);
  });

  it('asks nothing and says nothing for a file without UIDs', async () => {
    await open({ read: READ });
    expect(invokeMock.mock.calls.some(([command]) => command === 'get_events')).toBe(false);
    expect(screen.queryByText(/schon in „Privat“/)).toBeNull();
  });
});

describe('ImportDialog → invitations, as the calendar takes them (I6)', () => {
  it('keeps an invitation as someone else’s where the calendar keeps invitations', async () => {
    (CALENDARS[0] as { invitation_import?: string }).invitation_import = 'kept-tentative';
    await open({ read: READ });
    expect(
      await screen.findByText(
        /Einladungen von anderen behalten in „Privat“ Organisator und Teilnehmer, und niemand wird benachrichtigt\. Deine Antwort steht danach auf „Mit Vorbehalt“\./,
      ),
    ).toBeTruthy();
    pressImport('2 Termine importieren');
    await waitFor(() => expect(createRequests()).toHaveLength(2));
    const [plain, invitation] = createRequests();
    expect(plain.keeps_invitation).toBe(false);
    expect(invitation).toMatchObject({
      attendees: ['Max <max@example.org>'],
      organizer: 'erika@example.org',
      organized_elsewhere: true,
      keeps_invitation: true,
      send_invitations: false,
    });
  });

  it('says how a calendar takes the invitations when another is chosen', async () => {
    (CALENDARS[1] as { invitation_import?: string }).invitation_import = 'kept';
    await open({ read: READ });
    // Set aside in "Privat": asked on import, not said here (2026-11-30).
    await screen.findByRole('button', { name: '2 Termine importieren' });
    expect(announce).not.toHaveBeenCalledWith(expect.stringMatching(/eigenen, ohne Teilnehmer/));
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith(
        t('fileImport.invitation.listKept', { calendar: 'Arbeit' }),
      ),
    );
  });

  it('writes nothing when the question before the import is answered no', async () => {
    await open({ read: READ });
    await waitFor(() => {
      if (!screen.queryByRole('dialog', { name: 'Termine importieren?' })) {
        fireEvent.click(screen.getByRole('button', { name: '2 Termine importieren' }));
      }
      expect(screen.getByRole('dialog', { name: 'Termine importieren?' })).toBeTruthy();
    });
    const question = screen.getByRole('dialog', { name: 'Termine importieren?' });
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Termine importieren?' })).toBeNull());
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(createRequests()).toHaveLength(0);
  });

  it('imports what the question was about, though the calendar changes while it is open', async () => {
    // Review round 2: the yes runs the press's own import, as the phone does.
    await open({ read: READ });
    await waitFor(() => {
      if (!screen.queryByRole('dialog', { name: 'Termine importieren?' })) {
        fireEvent.click(screen.getByRole('button', { name: '2 Termine importieren' }));
      }
      expect(screen.getByRole('dialog', { name: 'Termine importieren?' })).toBeTruthy();
    });
    const question = screen.getByRole('dialog', { name: 'Termine importieren?' });
    expect(question.textContent).toMatch(/„Privat“/);
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    fireEvent.click(within(question).getByRole('button', { name: 'Importieren' }));
    await waitFor(() => expect(createRequests().length).toBeGreaterThan(0));
    expect(createRequests().every((request) => request.calendar_id === 'cal-home')).toBe(true);
  });

  it("asks about the file's reminders the calendar does not keep, as an import (review round 5)", async () => {
    for (const calendar of CALENDARS) {
      (calendar as { reminder_capabilities?: unknown }).reminder_capabilities = {
        after_start: false,
        before_end: false,
      };
    }
    const after = [{ kind: { type: 'relative' as const, minutes_before: -10 }, sound: null }];
    await open({
      read: {
        events: [
          event('Chorprobe', { reminders: after }),
          event('Sommerfest', { reminders: after }),
        ],
        skipped: [],
        replies: [],
      },
    });
    fireEvent.click(screen.getByRole('button', { name: '2 Termine importieren' }));
    const question = await screen.findByRole('dialog', { name: 'Trotzdem importieren?' });
    expect(question.textContent).toMatch(
      /2 Erinnerungen nach Beginn kämen in „Privat“ nicht an: Der Kalender speichert keine\. Trotzdem so importieren\?/,
    );
    expect(createRequests()).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem importieren' }));
    await waitFor(() => expect(createRequests()).toHaveLength(2));
  });

  it('imports nothing while it still asks whose they are', async () => {
    ownAddress.current = { 'cal-home': 'pending' };
    await open({ read: READ });
    pressImport('2 Termine importieren');
    expect(
      await screen.findByText(
        'Aperio prüft noch, welche dieser Termine du selbst organisierst. Versuche es gleich noch einmal.',
      ),
    ).toBeTruthy();
    expect(createRequests()).toHaveLength(0);
  });

  it('takes the account’s own meeting as a new appointment, with its invitees', async () => {
    ownAddress.current = { 'cal-home': 'Erika@Example.org' };
    await open({ read: READ });
    await waitFor(() =>
      expect(screen.queryByText(/Organisator und Teilnehmer/)).toBeNull(),
    );
    // Nothing is said about invitations: there is none of someone else's.
    expect(
      await screen.findByText(
        'In „export.ics“ stehen 2 Termine. Nicht übernommen: die Aufgabe „Geschenke besorgen“.',
      ),
    ).toBeTruthy();
    pressImport('2 Termine importieren');
    await waitFor(() => expect(createRequests()).toHaveLength(2));
    expect(createRequests()[1]).toMatchObject({
      attendees: ['Max <max@example.org>'],
      organized_elsewhere: false,
      keeps_invitation: false,
    });
  });
});

// The rows a calendar cannot take for their zones (K3, stage 3 step 3.5 of
// DESIGN-event-time-zone.md): unchecked with the reason, never written,
// named once the rest is imported; "Edit …" is the way to another zone, and
// another calendar judges them again.
describe('ImportDialog → zones the calendar cannot take (K3)', () => {
  const BERLIN = 'Europe/Berlin';
  const NEW_YORK = 'America/New_York';
  const ZONED: FileImport = {
    events: [
      event('Chorprobe', { tzid: BERLIN, end_tzid: BERLIN }),
      event('Messe', { tzid: NEW_YORK, end_tzid: NEW_YORK }),
    ],
    skipped: [],
    replies: [],
  };
  const onlyBerlin = (id: string) => {
    const calendar = CALENDARS.find((c) => c.id === id) as unknown as { time_zones: string[] };
    calendar.time_zones = [BERLIN];
  };
  const WAY_OUT =
    'wähle einen anderen Kalender, oder öffne ihn im Editor und ändere dort die Zeitzone.';
  const SOME = `„Arbeit“ kann das nicht speichern: „Messe“ (Zeitzone New York). Abgewählt; um ihn zu importieren, ${WAY_OUT}`;
  const withIds = (read: FileImport): FileImport => ({
    ...read,
    events: read.events.map((e) => ({ ...e, uid: `${e.title.toLowerCase()}-1` })),
  });
  const box = (name: RegExp) => screen.getByRole('checkbox', { name }) as HTMLInputElement;

  it('unchecks a row another calendar cannot take, says why, and writes the rest', async () => {
    onlyBerlin('cal-work');
    const onClose = await open({ read: ZONED });
    expect(box(/^Messe, /).checked).toBe(true);
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    // A change of calendar says it, and the note under the picker keeps it.
    expect(announce).toHaveBeenCalledWith(SOME);
    expect(screen.getByText(SOME)).toBeTruthy();
    const messe = box(/^Messe, .*, Zeitzone New York kann dieser Kalender nicht speichern$/);
    expect(messe.checked).toBe(false);
    expect(messe.getAttribute('aria-disabled')).toBe('true');
    // Its Edit stays: the editor is the way to another zone.
    expect(screen.getByRole('button', { name: '„Messe“ im Editor öffnen' })).toBeTruthy();

    pressImport('1 Termin importieren');
    // The list stays open on what it could not write, named, with the way out.
    expect(
      await screen.findByText(
        '1 Termin in „Arbeit“ importiert. Nicht importiert, weil „Arbeit“ das nicht speichern ' +
          `kann: „Messe“ (Zeitzone New York). Um ihn zu importieren, ${WAY_OUT}`,
      ),
    ).toBeTruthy();
    expect(onClose).not.toHaveBeenCalled();
    expect(createRequests()).toEqual([
      expect.objectContaining({ title: 'Chorprobe', tzid: BERLIN, end_tzid: BERLIN }),
    ]);
    expect(invalidateData).toHaveBeenCalled();
  });

  it('checks the row again in a calendar that takes it, and keeps what the person unchecked', async () => {
    onlyBerlin('cal-work');
    await open({ read: ZONED });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    expect(box(/^Messe, /).checked).toBe(false);
    fireEvent.click(box(/^Chorprobe, /));
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-home' } });
    expect(box(/^Messe, /).checked).toBe(true);
    expect(box(/^Messe, /).getAttribute('aria-disabled')).toBeNull();
    expect(box(/^Chorprobe, /).checked).toBe(false);
    expect(screen.queryByText(SOME)).toBeNull();
    pressImport('1 Termin importieren');
    await waitFor(() => expect(createRequests()).toHaveLength(1));
    expect(createRequests()[0]).toMatchObject({ title: 'Messe', calendar_id: 'cal-home', tzid: NEW_YORK });
  });

  it('does not check a refused row on a press, and says why', async () => {
    onlyBerlin('cal-work');
    await open({ read: ZONED });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    announce.mockClear();
    fireEvent.click(box(/^Messe, /));
    expect(box(/^Messe, /).checked).toBe(false);
    expect(announce).toHaveBeenCalledWith(SOME);
    expect(screen.getByRole('button', { name: '1 Termin importieren' })).toBeTruthy();
  });

  it('leaves the first calendar to the note, and says it where nothing else is chosen', async () => {
    onlyBerlin('cal-home');
    await open({ read: ZONED });
    const note = `„Privat“ kann das nicht speichern: „Messe“ (Zeitzone New York). Abgewählt; um ihn zu importieren, ${WAY_OUT}`;
    expect(screen.getByText(note)).toBeTruthy();
    expect(announce).not.toHaveBeenCalledWith(note);
    fireEvent.click(box(/^Chorprobe, /));
    pressImport('0 Termine importieren');
    expect(await screen.findByText(`Kein Termin ausgewählt. ${note}`)).toBeTruthy();
    expect(createRequests()).toEqual([]);
  });

  it('opens a refused row in the editor, and names it no more once created there', async () => {
    onlyBerlin('cal-work');
    await open({ read: ZONED });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    fireEvent.click(screen.getByRole('button', { name: '„Messe“ im Editor öffnen' }));
    const [, options] = openEventDialog.mock.calls[0];
    expect(options.calendarId).toBe('cal-work');
    expect(options.importFrom).toMatchObject({ title: 'Messe', tzid: NEW_YORK });
    act(() => options.onImported());
    expect(screen.getByText(/Messe, .*, importiert/)).toBeTruthy();
    expect(screen.queryByText(SOME)).toBeNull();
    // The rest goes in and the list closes: nothing is left it cannot take.
    pressImport('1 Termin importieren');
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith('1 Termin in „Arbeit“ importiert.'),
    );
  });

  // Review round 1: what a calendar holds, and whose the invitations are,
  // answer a moment after the change; a second announcement in that frame
  // would replace the first.
  it('says the rows a calendar cannot take with what it holds, in one announcement', async () => {
    onlyBerlin('cal-work');
    calendarRows.current = { 'cal-work': [{ ical_uid: 'chorprobe-1' }] };
    await open({ read: withIds(ZONED) });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith(
        `${SOME} Schon in „Arbeit“: „Chorprobe“. Abgewählt; wer einen anwählt, importiert ihn als Kopie.`,
      ),
    );
    expect(announce).not.toHaveBeenCalledWith(SOME);
  });

  it('says them with how the calendar takes the invitations, in one announcement', async () => {
    onlyBerlin('cal-work');
    (CALENDARS[1] as { invitation_import?: string }).invitation_import = 'kept';
    const invited: FileImport = {
      ...ZONED,
      events: ZONED.events.map((e) => ({ ...e, organizer: 'erika@example.org' })),
    };
    await open({ read: invited });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith(
        `${SOME} ${t('fileImport.invitation.listKept', { calendar: 'Arbeit' })}`,
      ),
    );
    expect(announce).not.toHaveBeenCalledWith(SOME);
  });

  it('drops what a change held back when another change comes first (review round 2)', async () => {
    onlyBerlin('cal-work');
    // What "Arbeit" holds is never answered: its sentences wait.
    calendarRows.current = { 'cal-work': 'pending' };
    await open({ read: withIds(ZONED) });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    await act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
    expect(announce).not.toHaveBeenCalledWith(expect.stringMatching(/kann das nicht speichern/));
    // The note says it meanwhile.
    expect(screen.getByText(SOME)).toBeTruthy();
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-home' } });
    await act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
    expect(announce).not.toHaveBeenCalledWith(expect.stringMatching(/Arbeit/));
  });

  it('says it once whose the appointments are is known, though nothing else is said', async () => {
    onlyBerlin('cal-work');
    // "Arbeit" sets someone else's invitations aside: no list sentence.
    const invited: FileImport = {
      ...ZONED,
      events: ZONED.events.map((e) => ({ ...e, organizer: 'erika@example.org' })),
    };
    await open({ read: invited });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    await waitFor(() => expect(announce).toHaveBeenCalledWith(SOME));
  });

  it('offers no copy of a held row it cannot take, and closes without naming it', async () => {
    onlyBerlin('cal-work');
    calendarRows.current = { 'cal-work': [{ ical_uid: 'messe-1' }] };
    const onClose = await open({ read: withIds(ZONED) });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    expect(await screen.findByText('Schon in „Arbeit“: „Messe“. Abgewählt.')).toBeTruthy();
    // The note shows once the calendar answers; the announcement waits for
    // whose the invitations are, too.
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith(`${SOME} Schon in „Arbeit“: „Messe“. Abgewählt.`),
    );
    // Held, so not to be written: nothing left out for its zone.
    pressImport('1 Termin importieren');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(announce).toHaveBeenCalledWith('1 Termin in „Arbeit“ importiert.');
    expect(createRequests().map((r) => r.title)).toEqual(['Chorprobe']);
  });

  it('closes without naming a refused row the person unchecked', async () => {
    onlyBerlin('cal-work');
    const onClose = await open({ read: ZONED });
    fireEvent.click(box(/^Messe, /));
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    // Nothing chosen: the row the person unchecked is not why.
    fireEvent.click(box(/^Chorprobe, /));
    pressImport('0 Termine importieren');
    expect(await screen.findByText('Kein Termin ausgewählt.')).toBeTruthy();
    fireEvent.click(box(/^Chorprobe, /));
    pressImport('1 Termin importieren');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(announce).toHaveBeenCalledWith('1 Termin in „Arbeit“ importiert.');
  });

  it('says nothing again when the list comes back from the editor', async () => {
    onlyBerlin('cal-work');
    const outcome = { read: structuredClone(ZONED) };
    await openSame(outcome);
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    expect(announce).toHaveBeenCalledWith(SOME);
    fireEvent.click(screen.getByRole('button', { name: '„Chorprobe“ im Editor öffnen' }));
    cleanup();
    announce.mockClear();
    await openSame(outcome);
    expect(screen.getByText(SOME)).toBeTruthy();
    expect(announce).not.toHaveBeenCalled();
  });

  it('leaves a calendar that arrives after the list to the note', async () => {
    onlyBerlin('cal-home');
    STORE.calendars = [];
    const { ImportDialog } = await import('./ImportDialog');
    const outcome = { read: structuredClone(ZONED) };
    const view = render(
      <ImportDialog isOpen onClose={vi.fn()} fileName="export.ics" outcome={outcome} />,
    );
    STORE.calendars = CALENDARS;
    view.rerender(<ImportDialog isOpen onClose={vi.fn()} fileName="export.ics" outcome={outcome} />);
    await act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
    expect(screen.getByText(/^„Privat“ kann das nicht speichern: „Messe“/)).toBeTruthy();
    expect(announce).not.toHaveBeenCalledWith(expect.stringMatching(/kann das nicht speichern/));
  });

  it('writes a row with times without its zone where the calendar stores none (K7)', async () => {
    (CALENDARS[1] as unknown as { time_zones: string }).time_zones = 'none';
    await open({ read: ZONED });
    fireEvent.change(screen.getByLabelText('In Kalender'), { target: { value: 'cal-work' } });
    expect(screen.queryByText(/nicht speichern/)).toBeNull();
    pressImport('2 Termine importieren');
    await waitFor(() => expect(createRequests()).toHaveLength(2));
    expect(createRequests().map((r) => [r.tzid, r.end_tzid])).toEqual([
      [null, null],
      [null, null],
    ]);
  });
});

describe('ImportDialog → nothing to import', () => {
  it('says the file holds no appointment, and what it held', async () => {
    await open({
      read: { events: [], skipped: [{ kind: 'cancelled', title: 'Abgesagt: X' }], replies: [] },
    });
    expect(
      screen.getByText(
        'In „export.ics“ steht kein Termin, der sich importieren lässt. ' +
          'Nicht übernommen: die Absage „Abgesagt: X“.',
      ),
    ).toBeTruthy();
  });

  it('says what became of each answer a reply file brought', async () => {
    const reply = {
      uid: 'jf-1@aperio',
      address: 'lea@example.org',
      status: 'accepted' as const,
      sequence: 0,
    };
    const { ImportDialog } = await import('./ImportDialog');
    render(
      <ImportDialog
        isOpen
        onClose={vi.fn()}
        fileName="Antwort.ics"
        outcome={{
          read: { events: [], skipped: [], replies: [reply] },
          answered: [
            {
              guest: 'Lea Beispiel',
              address: 'lea@example.org',
              status: 'accepted',
              title: 'Jour fixe',
              result: { kind: 'at_provider' },
            },
            {
              guest: 'bo@example.org',
              address: 'bo@example.org',
              status: 'declined',
              result: { kind: 'no_meeting' },
            },
          ],
        }}
      />,
    );
    expect(
      screen.getByText(
        'Zusage von Lea Beispiel eingetragen: Jour fixe. ' +
          'Zur Antwort von bo@example.org steht kein Termin in den Kalendern, die Aperio ' +
          'geladen hat. Nichts geändert.',
      ),
    ).toBeTruthy();
  });

  it('says a failure in words', async () => {
    await open({ failed: { code: 'unsupported', message: 'no import format reads export.ics' } });
    expect(
      screen.getByText(
        '„export.ics“ ließ sich nicht importieren: Aperio kann Dateien dieser Art nicht importieren.',
      ),
    ).toBeTruthy();
  });
});
