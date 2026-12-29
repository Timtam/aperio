import { afterEach, describe, expect, it, vi } from 'vitest';
import { markShownInNotice } from '@aperio/shared';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../../api/types';
import { Facts, coreError, phoneError } from '../../testing/coreErrors';
import { asks, READY, refused, removed } from '../../testing/removals';

/**
 * The Delete key in a view asks what the core asks, as the editor does, and Ctrl+D
 * duplicates. WeekView, DayView and MonthView share both ways.
 */

const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn((_command: string, _payload?: unknown) => Promise.resolve([] as unknown)),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const ICLOUD = {
  id: 'cal-icloud',
  name: 'iCloud',
  read_only: false,
  supports_scheduling: true,
  always_notifies_attendees: true,
  notifier_name: 'iCloud',
} as unknown as Calendar;

const MEETING = {
  id: 'ev-1',
  calendar_id: 'cal-icloud',
  title: 'Planung',
  description: null,
  location: null,
  start: new Date(2026, 5, 15, 10, 0).toISOString(),
  end: new Date(2026, 5, 15, 11, 0).toISOString(),
  all_day: false,
  recurrence: null,
  color_label: null,
  reminders: [],
  attendees: ['bob@example.com'],
  organizer: 'me@example.com',
  organized_elsewhere: false,
} as unknown as CalendarEvent;

// Stable identities: a fresh array per render would re-derive the rows forever.
const EVENTS = [MEETING];
const CALENDAR_BY_ID = new Map([[ICLOUD.id, ICLOUD]]);
const GROUPS: unknown[] = [];
const STORE = {
  calendars: [ICLOUD],
  colorLabels: [],
  selectedCalendarIds: new Set([ICLOUD.id]),
};
const VIEW_STATE = { anchor: new Date(2026, 5, 15), weekStartsOn: 1, weekNumbers: true };
/** How often the view asked for its data to be read again. */
let invalidations = 0;
/** What the "please wait" dialog said where a write failed (decision 210). */
const noticed: string[] = [];
/** Whether the dialog's wait marks a failure as said, as DialogState does. */
let waitSaysFailures = false;
const DIALOG_STATE = {
  openEventDialog: () => {},
  openMoveCopy: () => {},
  readWait: () => <T,>(read: () => Promise<T>) => read(),
  invalidateData: () => {
    invalidations += 1;
  },
  dataVersion: 0,
  stepWriteWait:
    (failure: (err: unknown) => string) =>
    async <T,>(_inSteps: boolean, write: () => Promise<T>): Promise<T> => {
      try {
        return await write();
      } catch (err) {
        if (!waitSaysFailures) throw err;
        noticed.push(failure(err));
        throw markShownInNotice(err);
      }
    },
};
const MENU = { openForEvent: () => {} };
/** What the view announced, in order. */
const announced: string[] = [];
const announce = (message: string) => {
  announced.push(message);
};

vi.mock('../../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../../state/useEvents', () => ({
  useEvents: () => ({ events: EVENTS, calendarById: CALENDAR_BY_ID, loading: false }),
}));
vi.mock('../../state/useEventGroups', () => ({
  useEventGroups: (events: CalendarEvent[]) => ({ groups: GROUPS, events }),
}));
vi.mock('../../state/useChipContextMenu', () => ({ useChipContextMenu: () => MENU }));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../DayCheckInButton', () => ({ DayCheckInButton: () => null }));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  invokeMock.mockImplementation(() => Promise.resolve([] as unknown));
  announced.length = 0;
  noticed.length = 0;
  waitSaysFailures = false;
});

describe('AgendaView → Ctrl+D in a calendar Aperio cannot write to', () => {
  it('says so, and writes no duplicate', async () => {
    const before = ICLOUD.read_only;
    (ICLOUD as unknown as { read_only: boolean }).read_only = true;
    try {
      const { AgendaView } = await import('./AgendaView');
      render(<AgendaView />);
      const list = await screen.findByRole('listbox');
      await screen.findByText(/Planung/);
      fireEvent.keyDown(list, { key: 'd', ctrlKey: true });
      await waitFor(() =>
        expect(announced).toContain(
          '„Planung“ steht in einem Kalender, den Aperio nicht bearbeiten kann. Es wurde nichts dupliziert.',
        ),
      );
      expect(invokeMock.mock.calls.some((call) => call[0] === 'create_event')).toBe(false);
    } finally {
      (ICLOUD as unknown as { read_only: boolean }).read_only = before;
    }
  });
});

describe('AgendaView → Ctrl+D on an appointment that loses something as a copy', () => {
  it('asks in the view, and duplicates on Yes', async () => {
    const meeting = MEETING as unknown as { cancelled?: boolean };
    meeting.cancelled = true;
    try {
      const { AgendaView } = await import('./AgendaView');
      render(<AgendaView />);
      const list = await screen.findByRole('listbox');
      await screen.findByText(/Planung/);
      fireEvent.keyDown(list, { key: 'd', ctrlKey: true });
      const question = await screen.findByRole('dialog', { name: 'Trotzdem duplizieren?' });
      expect(question.textContent).toMatch(/Dieser Termin ist abgesagt/);
      const created = () => invokeMock.mock.calls.filter(([command]) => command === 'create_event');
      expect(created()).toHaveLength(0);
      fireEvent.click(screen.getByRole('button', { name: 'Trotzdem duplizieren' }));
      await waitFor(() => expect(created()).toHaveLength(1));
    } finally {
      delete meeting.cancelled;
    }
  });
});

describe('AgendaView → the Delete key', () => {
  /** Press it, with the core answering `steps`. */
  async function pressDelete(...steps: unknown[]) {
    invokeMock.mockImplementation((command: string) => {
      if (command !== 'remove_event') return Promise.resolve([] as unknown);
      const step = steps.shift();
      return step instanceof Error ? Promise.reject(step) : Promise.resolve(step);
    });
    const { AgendaView } = await import('./AgendaView');
    render(<AgendaView />);
    const list = await screen.findByRole('listbox');
    await screen.findByText(/Planung/);
    invalidations = 0;
    act(() => list.focus());
    fireEvent.keyDown(list, { key: 'Delete' });
    return list;
  }
  const taken = () =>
    invokeMock.mock.calls
      .filter(([command]) => command === 'remove_event')
      .map(([, args]) => (args as { removal: unknown }).removal);

  it('asks what the core asks, and says and shows what became of it', async () => {
    const list = await pressDelete(
      asks('guests', 'Absagen?', { leave: '!Ohne Nachricht', tell: '!Absagen' }),
      removed('Abgesagt.'),
    );
    const question = await screen.findByRole('dialog', { name: 'Absagen? (Titel)' });
    expect(question).toHaveAccessibleDescription('Absagen?');
    fireEvent.click(screen.getByRole('button', { name: 'Absagen' }));
    await waitFor(() => expect(announced).toEqual(['Abgesagt.']));
    expect(invalidations).toBe(1);
    expect(taken()).toEqual([
      expect.objectContaining({ event_id: 'ev-1', calendar_id: 'cal-icloud', answers: {} }),
      expect.objectContaining({ answers: { guests: 'tell' } }),
    ]);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(list).toHaveFocus();
  });

  it('goes from one question to the next without touching the list behind', async () => {
    const list = await pressDelete(
      asks('reach', 'Wie viel?', { series: '!Alle' }),
      asks('meeting', 'Das Meeting auch?', { keep: 'Behalten' }),
      READY,
      removed('Weg.'),
    );
    const focused = vi.fn();
    list.addEventListener('focus', focused);
    fireEvent.click(await screen.findByRole('button', { name: 'Alle' }));
    // It stays up, answered, until the next one is there.
    expect(screen.getByRole('dialog', { name: 'Wie viel? (Titel)' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Alle' }));
    const keep = await screen.findByRole('button', { name: 'Behalten' });
    await act(async () => {});
    expect(keep).toHaveFocus();
    expect(focused).not.toHaveBeenCalled();
    fireEvent.click(keep);
    await waitFor(() => expect(announced).toEqual(['Weg.']));
    expect(taken()).toHaveLength(4);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(list).toHaveFocus();
  });

  it('asks about one deletion at a time', async () => {
    const list = await pressDelete(
      asks('sure', 'Löschen?', { yes: '!Löschen' }),
      READY,
      removed('Weg.'),
      asks('sure', 'Löschen?', { yes: '!Löschen' }),
    );
    fireEvent.keyDown(list, { key: 'Delete' });
    fireEvent.click(await screen.findByRole('button', { name: 'Löschen' }));
    await waitFor(() => expect(announced).toEqual(['Weg.']));
    expect(taken()).toHaveLength(3);
    // The next one is asked about.
    fireEvent.keyDown(list, { key: 'Delete' });
    expect(await screen.findByRole('dialog', { name: 'Löschen? (Titel)' })).toBeInTheDocument();
  });

  it('does nothing more where you call it off', async () => {
    const list = await pressDelete(asks('sure', 'Löschen?', { yes: '!Löschen' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(list).toHaveFocus());
    expect(taken()).toHaveLength(1);
    expect(announced).toEqual([]);
    expect(invalidations).toBe(0);
  });

  it('says why it did not go, and reads the list again: it may have landed in part', async () => {
    await pressDelete(refused('Der Kalender ist nur lesbar.'));
    await waitFor(() => expect(announced).toEqual(['Der Kalender ist nur lesbar.']));
    expect(invalidations).toBe(1);
  });

  it('says a call that broke off in words, not as its token', async () => {
    await pressDelete(phoneError(Facts.refused('day-zone-unreadable', 'no-zone')));
    await waitFor(() => expect(announced).toHaveLength(1));
    expect(announced[0]).toMatch(/Zeitzone, die Aperio nicht lesen kann/);
    expect(announced[0]).not.toMatch(/day-zone-unreadable|forbidden:/);
  });
});

describe('AgendaView → Ctrl+D', () => {
  it('says the duplicate and reads the calendar again, so it shows', async () => {
    invalidations = 0;
    const { AgendaView } = await import('./AgendaView');
    render(<AgendaView />);
    const list = await screen.findByRole('listbox');
    await screen.findByText(/Planung/);
    fireEvent.keyDown(list, { key: 'd', ctrlKey: true });
    await waitFor(() => expect(announced.length).toBeGreaterThan(0));
    expect(announced.at(-1)).toMatch(/„Planung" wurde dupliziert|"Planung" duplicated/);
    expect(invalidations).toBeGreaterThan(0);
  });
});

describe('AgendaView → Ctrl+D on a zone its calendar cannot store', () => {
  it('says the zone and the way out in the event, and writes nothing (K2)', async () => {
    const calendar = ICLOUD as unknown as { time_zones?: unknown };
    const meeting = MEETING as unknown as { tzid?: unknown; end_tzid?: unknown };
    const before = { zones: calendar.time_zones, tzid: meeting.tzid, end: meeting.end_tzid };
    calendar.time_zones = ['Europe/Berlin'];
    meeting.tzid = 'America/New_York';
    meeting.end_tzid = 'America/New_York';
    try {
      const { AgendaView } = await import('./AgendaView');
      render(<AgendaView />);
      const list = await screen.findByRole('listbox');
      await screen.findByText(/Planung/);
      fireEvent.keyDown(list, { key: 'd', ctrlKey: true });
      await waitFor(() => expect(announced.length).toBeGreaterThan(0));
      expect(announced).toEqual([
        'Dieser Kalender kann die Zeitzone New York nicht speichern. Ändere die Zeitzone im Termin.',
      ]);
      expect(invokeMock.mock.calls.some((call) => call[0] === 'create_event')).toBe(false);
    } finally {
      calendar.time_zones = before.zones;
      meeting.tzid = before.tzid;
      meeting.end_tzid = before.end;
    }
  });
});

describe('AgendaView → Ctrl+D that fails', () => {
  it('says it in words, with the reason (decision 261)', async () => {
    invokeMock.mockImplementation((command: string) =>
      command === 'create_event'
        ? Promise.reject(new Error('Der Server antwortet nicht'))
        : Promise.resolve([] as unknown),
    );
    const { AgendaView } = await import('./AgendaView');
    render(<AgendaView />);
    const list = await screen.findByRole('listbox');
    await screen.findByText(/Planung/);
    fireEvent.keyDown(list, { key: 'd', ctrlKey: true });
    await waitFor(() => expect(announced.length).toBeGreaterThan(0));
    expect(announced.at(-1)).toMatch(/konnte nicht dupliziert werden|could not be duplicated/);
    expect(announced.at(-1)).toMatch(/Der Server antwortet nicht/);
  });

  it('says a copy that may stand, not to repeat it, and reads the calendar again (210)', async () => {
    invalidations = 0;
    invokeMock.mockImplementation((command: string) =>
      command === 'create_event'
        ? Promise.reject(coreError(Facts.createdMayStand('no-occurrence')))
        : Promise.resolve([] as unknown),
    );
    const { AgendaView } = await import('./AgendaView');
    render(<AgendaView />);
    const list = await screen.findByRole('listbox');
    await screen.findByText(/Planung/);
    fireEvent.keyDown(list, { key: 'd', ctrlKey: true });
    await waitFor(() => expect(announced.length).toBeGreaterThan(0));
    expect(announced.at(-1)).toMatch(/möglicherweise doppelt im Kalender|may now be in the calendar twice/);
    expect(announced.at(-1)).toMatch(/wiederhole es nicht|do not repeat/);
    expect(invalidations).toBeGreaterThan(0);
  });

  it('says a failure once: not again where the waiting dialog said it', async () => {
    waitSaysFailures = true;
    invokeMock.mockImplementation((command: string) =>
      command === 'create_event'
        ? Promise.reject(coreError(Facts.deletionsNotKept('no-occurrence')))
        : Promise.resolve([] as unknown),
    );
    const { AgendaView } = await import('./AgendaView');
    render(<AgendaView />);
    const list = await screen.findByRole('listbox');
    await screen.findByText(/Planung/);
    fireEvent.keyDown(list, { key: 'd', ctrlKey: true });
    await waitFor(() => expect(noticed.length).toBe(1));
    expect(noticed[0]).toMatch(/konnte nicht dupliziert werden|could not be duplicated/);
    // A tick for anything the view would say after it.
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(announced).toHaveLength(0);
    waitSaysFailures = false;
  });

  it('duplicates once while a Ctrl+D is on its way', async () => {
    let answer = () => {};
    invokeMock.mockImplementation((command: string) =>
      command === 'create_event'
        ? new Promise((resolve) => {
            answer = () => resolve({ ...MEETING, id: 'copy' });
          })
        : Promise.resolve([] as unknown),
    );
    const { AgendaView } = await import('./AgendaView');
    render(<AgendaView />);
    const list = await screen.findByRole('listbox');
    await screen.findByText(/Planung/);
    fireEvent.keyDown(list, { key: 'd', ctrlKey: true });
    fireEvent.keyDown(list, { key: 'd', ctrlKey: true });
    await waitFor(() =>
      expect(invokeMock.mock.calls.filter((c) => c[0] === 'create_event')).toHaveLength(1),
    );
    answer();
    await waitFor(() => expect(announced.length).toBeGreaterThan(0));
    expect(invokeMock.mock.calls.filter((c) => c[0] === 'create_event')).toHaveLength(1);
  });
});
