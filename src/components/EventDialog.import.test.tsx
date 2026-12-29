import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, ImportedEvent } from '../api/types';
import { goes, HELD, looked } from '../testing/fileImport';
import { words } from '../testing/removals';
import { notSaved, saved, savedBy } from '../testing/saving';
import { stored } from '../testing/settingsHost';

/**
 * An appointment read from a file fills the editor as it stands
 * (DESIGN-file-import.md): its day and time — unlike a title suggestion,
 * whose day stays the one the editor opened on —, its series with the
 * file's gaps and zone, and the import's note as the first stop. The
 * calendar is the editor's own default: the picker is where it goes.
 */

/** What the calendar makes of the appointment: a new one of its own. */
const looksInto = vi.hoisted(() => ({ current: (): unknown => null }));
/** What becomes of a save, where it does not just stand. */
const becomes = vi.hoisted(() => ({ current: null as unknown }));
const invokeMock = vi.hoisted(() =>
  vi.fn((command: string, payload?: unknown) => {
    if (command === 'look_into_calendar') return Promise.resolve(looksInto.current());
    if (command === 'save_event') return Promise.resolve(becomes.current ?? saved(payload));
    return Promise.resolve([]);
  }),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS: Calendar[] = [
  {
    id: 'cal-local',
    name: 'Kalender',
    read_only: false,
    account_id: 'local',
  } as unknown as Calendar,
];
const STORE = {
  calendars: CALENDARS as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-local']) as ReadonlySet<string>,
};
const DIALOG_STATE = { invalidateData: () => {} };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
/** This signature is bound to that calendar. */
function bound(calendarId: string) {
  stored.signatures = [{ id: 'sig-1', name: 'Büro', body: 'Grüße, Toni' }];
  stored.calendars[calendarId] = { signature: 'sig-1' };
}
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});

beforeEach(() => {
  looksInto.current = () => looked([goes()]);
});
afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  becomes.current = null;
  CALENDARS.splice(1);
  STORE.selectedCalendarIds = new Set(['cal-local']);
  delete (CALENDARS[0] as { time_zones?: unknown }).time_zones;
});

const sent = () => savedBy(invokeMock.mock.calls);
const edited = () => sent()[0].edited;

const SERIES: ImportedEvent = {
  uid: 'teams-series-0001@example.org',
  title: 'Jour fixe',
  description: 'Teams-Besprechung',
  location: 'Raum 3.14',
  start: '2026-11-02T09:00:00Z',
  end: '2026-11-02T09:30:00Z',
  all_day: false,
  recurrence: {
    rrule: 'FREQ=WEEKLY;BYDAY=MO',
    exceptions: ['2026-11-09T09:00:00Z', '2026-11-16T09:00:00Z'],
  },
  tzid: 'Europe/Berlin',
  end_tzid: 'Europe/Berlin',
  reminders: [{ kind: { type: 'relative', minutes_before: 15 }, sound: null }],
  attendees: [],
};

async function openImport(onImported = () => {}, importFrom: ImportedEvent = SERIES) {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog
        isOpen
        onClose={() => {}}
        event={null}
        importFrom={importFrom}
        importNote="Nicht übernommen: die Aufgabe „Geschenke besorgen“."
        onImported={onImported}
      />
    </StrictMode>,
  );
  // What the editor loads beside the form (sounds, the signature, the
  // calendar's answers) lands inside act; a pending answer stays out.
  await act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
}


const create = () => fireEvent.click(screen.getByRole('button', { name: /^anlegen$/i }));

describe('EventDialog → an appointment from a file', () => {
  it('opens on the file’s day and says what was left out first', async () => {
    await openImport();
    expect(screen.getByRole('dialog', { name: 'Termin aus Datei' })).toBeTruthy();
    expect(
      screen.getByText('Nicht übernommen: die Aufgabe „Geschenke besorgen“.'),
    ).toBeTruthy();
    const title = screen.getByRole('combobox', { name: /^titel$/i }) as HTMLInputElement;
    expect(title.value).toBe('Jour fixe');
    const startDate = new Date(SERIES.start);
    const pad = (n: number) => String(n).padStart(2, '0');
    const day = `${startDate.getFullYear()}-${pad(startDate.getMonth() + 1)}-${pad(startDate.getDate())}`;
    expect(screen.getAllByDisplayValue(day).length).toBeGreaterThan(0);
    expect(screen.getByDisplayValue('Raum 3.14')).toBeTruthy();
  });

  it('is saved with the file’s zone, beside the file itself, and says so', async () => {
    const onImported = vi.fn();
    await openImport(onImported);
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(edited()).toMatchObject({
      calendar_id: 'cal-local',
      start: '2026-11-02T09:00:00.000Z',
      tzid: SERIES.tzid,
      end_tzid: SERIES.end_tzid,
      reminders: SERIES.reminders,
      repeat: { rrule: SERIES.recurrence?.rrule },
    });
    // Its gaps, and its UID, by which importing it again finds it (I4).
    expect(sent()[0]).toMatchObject({
      opened: null,
      from_file: { event: SERIES, into: 'new', held: 'no' },
    });
    await waitFor(() => expect(onImported.mock.calls).toEqual([['whole']]));
  });

  it('keeps the file’s zones of an appointment that does not repeat (F4)', async () => {
    // A flight from Berlin to New York, as the file names its edges.
    await openImport(() => {}, {
      ...SERIES,
      uid: 'flight-0001@example.org',
      recurrence: undefined,
      tzid: 'Europe/Berlin',
      end_tzid: 'America/New_York',
    });
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(edited().repeat.rrule).toBeNull();
    expect(edited().tzid).toBe('Europe/Berlin');
    expect(edited().end_tzid).toBe('America/New_York');
  });

  it('refuses a file’s zone the calendar cannot store, and says why (E4, 136a)', async () => {
    (CALENDARS[0] as { time_zones?: unknown }).time_zones = ['Europe/Berlin'];
    await openImport(() => {}, {
      ...SERIES,
      uid: 'flight-0002@example.org',
      recurrence: undefined,
      tzid: 'Europe/Berlin',
      end_tzid: 'America/New_York',
    });
    create();
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Dieser Kalender kann die Zeitzone New York nicht speichern. Wähle eine andere Zeitzone oder einen anderen Kalender.',
    );
    expect(sent()).toHaveLength(0);
  });

  it('tells the list one that may stand, so it is not offered again', async () => {
    // Review round 16 of #128: only one that landed whole marked the list's
    // row; one that stood in part stayed checked there.
    becomes.current = notSaved('Er steht möglicherweise doch.', { may_stand: true });
    const onImported = vi.fn();
    await openImport(onImported);
    create();
    await waitFor(() => expect(onImported).toHaveBeenCalledWith('in_part'));
    expect((await screen.findByRole('alert')).textContent).toContain('möglicherweise');
  });

  it('gives a series the file keeps in UTC no zone of the device', async () => {
    const { EventDialog } = await import('./EventDialog');
    const utcSeries: ImportedEvent = {
      ...SERIES,
      recurrence: { rrule: 'FREQ=DAILY;COUNT=3', exceptions: [] },
      tzid: undefined,
    };
    render(<EventDialog isOpen onClose={() => {}} event={null} importFrom={utcSeries} />);
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(edited()).toMatchObject({ tzid: null, repeat: { rrule: 'FREQ=DAILY;COUNT=3' } });
    expect(sent()[0].on_utc).toBeNull();
  });

  it('hands over that the calendar holds it already', async () => {
    looksInto.current = () => looked([HELD]);
    await openImport();
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0].from_file?.held).toBe('yes');
  });

  it('creates nothing while it still asks', async () => {
    looksInto.current = () => new Promise(() => {});
    await openImport();
    create();
    expect(
      await screen.findByText(
        'Aperio prüft noch, ob dieser Termin schon in „Kalender“ steht. Versuche es gleich noch einmal.',
      ),
    ).toBeTruthy();
    expect(sent()).toHaveLength(0);
  });
});

describe('EventDialog → an invitation from a file, as the calendar takes it (I6)', () => {
  const INVITATION: ImportedEvent = {
    ...SERIES,
    organizer: 'boss@example.org',
    attendees: ['Toni <toni@example.org>', 'gast@example.org'],
  };

  /** A calendar that keeps it as theirs. */
  const THEIRS = goes({ into: 'invitation', kept: words('Eine Einladung von boss@example.org.') });

  it('keeps the account’s signature out of someone else’s invitation', async () => {
    // Moved from one calendar that keeps invitations to another that carries
    // a signature: the form is not filled from the file again, so only the
    // lock keeps the block out.
    looksInto.current = () => looked([THEIRS]);
    CALENDARS.push({
      id: 'cal-office',
      name: 'Büro',
      read_only: false,
      account_id: 'local',
    } as unknown as Calendar);
    STORE.selectedCalendarIds = new Set(['cal-local', 'cal-office']);
    bound('cal-office');
    await openImport(() => {}, INVITATION);
    await screen.findByText(/Eine Einladung von boss@example\.org/);
    fireEvent.change(screen.getByRole('combobox', { name: /^kalender$/i }), {
      target: { value: 'cal-office' },
    });
    await screen.findByText(/Eine Einladung von boss@example\.org/);
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(edited().description).toBe('Teams-Besprechung');
  });

  it('gives the account’s own meeting from a file no signature either', async () => {
    // One rule for every import (Toni, 2026-10-26): the description stays as
    // the file gave it, though the calendar carries a signature and the
    // fields are open.
    bound('cal-local');
    await openImport(() => {}, INVITATION);
    screen.getByRole('combobox', { name: /^titel$/i });
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(edited().description).toBe('Teams-Besprechung');
  });

  it('keeps focus on the title when the fields open after the owner check', async () => {
    // Nothing before the title: it is the first stop, locked while it is
    // asked whose the meeting is.
    let answer = (_: unknown) => {};
    looksInto.current = () => new Promise((resolve) => void (answer = resolve));
    const { EventDialog } = await import('./EventDialog');
    render(
      <EventDialog isOpen onClose={() => {}} event={null} importFrom={INVITATION} importNote={null} />,
    );
    await act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
    const locked = screen.getByDisplayValue('Jour fixe');
    locked.focus();
    expect(document.activeElement).toBe(locked);
    // The account's own meeting: the title becomes a field to type into.
    await act(async () => {
      answer(looked([goes()]));
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    const title = screen.getByRole('combobox', { name: /^titel$/i });
    expect(document.activeElement).toBe(title);
  });

  it('keeps someone else’s invitation where the calendar keeps invitations, locked as received', async () => {
    looksInto.current = () => looked([THEIRS]);
    await openImport(() => {}, INVITATION);
    expect(await screen.findByText('Eine Einladung von boss@example.org.')).toBeTruthy();
    // The content as the organizer sent it: no field to type into.
    expect(screen.queryByRole('combobox', { name: /^titel$/i })).toBeNull();
    expect(screen.queryByRole('checkbox', { name: /benachrichtigen/i })).toBeNull();
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0].from_file).toEqual({ event: INVITATION, into: 'invitation', held: 'no' });
    expect(edited()).toMatchObject({
      title: 'Jour fixe',
      // The file's series on its own zone, as the core saves it (H1).
      start: '2026-11-02T09:00:00.000Z',
      repeat: { rrule: 'FREQ=WEEKLY;BYDAY=MO' },
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    });
  });

  it('shows a locked invitation on its own clock with its zone to read, and refuses a zone the calendar cannot store (H1, E4)', async () => {
    looksInto.current = () => looked([THEIRS]);
    (CALENDARS[0] as { time_zones?: unknown }).time_zones = ['America/New_York'];
    // The device in New York: the file's Berlin is another clock.
    const real = new Intl.DateTimeFormat().resolvedOptions();
    vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
      ...real,
      timeZone: 'America/New_York',
    });
    await openImport(() => {}, INVITATION);
    await screen.findByText(/^Eine Einladung von boss@example\.org/);
    // 09:00Z is 10:00 in Berlin: the file's own clock, named in the label.
    expect((screen.getByLabelText(/^startzeit \(berlin\)$/i) as HTMLInputElement).value).toBe('10:00');
    const line = screen.getByRole('textbox', { name: /^zeitzone beginn$/i }) as HTMLTextAreaElement;
    expect(line.value).toMatch(/^Berlin, Europa, UTC\+01:00/);
    expect(screen.queryByRole('button', { name: /^zeitzone beginn: /i })).toBeNull();
    // Said after the end's zone before the save, too: only another calendar.
    const refusal = screen.getByRole('textbox', { name: /^zeitzone beginn und ende$/i }) as HTMLTextAreaElement;
    expect(refusal.value).toBe('Dieser Kalender kann die Zeitzone Berlin nicht speichern. Wähle einen anderen Kalender.');
    const end = screen.getByRole('textbox', { name: /^zeitzone ende$/i });
    expect((end.compareDocumentPosition(refusal) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0).toBe(true);
    create();
    // No zone can be chosen in an invitation as received: only another calendar.
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Dieser Kalender kann die Zeitzone Berlin nicht speichern. Wähle einen anderen Kalender.',
    );
    expect(sent()).toHaveLength(0);
    vi.restoreAllMocks();
  });

  it('opens its fields where the calendar makes it the account’s own', async () => {
    looksInto.current = () => looked([goes({ into: 'set-aside' })]);
    await openImport(() => {}, INVITATION);
    // Its content can be changed.
    expect(await screen.findByRole('combobox', { name: /^titel$/i })).toBeTruthy();
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0].from_file?.into).toBe('set-aside');
    expect(edited().attendees).toEqual([]);
  });

  it('keeps the invitees of one that is the account’s own already', async () => {
    await openImport(() => {}, INVITATION);
    expect(await screen.findByRole('combobox', { name: /^titel$/i })).toBeTruthy();
    expect(screen.queryByText(/Eine Einladung von/)).toBeNull();
    create();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0].from_file?.into).toBe('new');
    expect(edited().attendees).toEqual(['Toni <toni@example.org>', 'gast@example.org']);
  });
});
