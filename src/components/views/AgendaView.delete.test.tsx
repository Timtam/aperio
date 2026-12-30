import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../../api/types';
import { Facts, phoneError } from '@aperio/shared/testing/coreErrors';
import { LOSES, asksFirst, brought, broughtBy } from '@aperio/shared/testing/bringing';
import { asks, READY, refused, removed } from '@aperio/shared/testing/removals';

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
const STORE = {
  calendars: [ICLOUD],
  colorLabels: [],
  selectedCalendarIds: new Set([ICLOUD.id]),
};
const VIEW_STATE = { anchor: new Date(2026, 5, 15) };
/** How often the view asked for its data to be read again. */
let invalidations = 0;
const DIALOG_STATE = {
  openEventDialog: () => {},
  openMoveCopy: () => {},
  readWait: () => <T,>(read: () => Promise<T>) => read(),
  invalidateData: () => {
    invalidations += 1;
  },
  dataVersion: 0,
  stepWriteWait: () => async <T,>(_inSteps: boolean, write: () => Promise<T>) => write(),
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
vi.mock('../../state/useCalendarView', async () => {
  const { showing } = await import('@aperio/shared/testing/calendarWindow');
  return {
    useCalendarView: () =>
      showing({ events: EVENTS, calendarById: CALENDAR_BY_ID, loading: false }),
  };
});
vi.mock('../../state/useChipContextMenu', () => ({ useChipContextMenu: () => MENU }));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../DayCheckInButton', () => ({ DayCheckInButton: () => null }));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  invokeMock.mockImplementation(() => Promise.resolve([] as unknown));
  announced.length = 0;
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
  it('duplicates the event, and asks here what the core asks before', async () => {
    const answer = asksFirst(LOSES, brought('Dupliziert.'));
    invokeMock.mockImplementation(async (command, payload) =>
      command === 'bring_event' ? answer(payload) : [],
    );
    const { AgendaView } = await import('./AgendaView');
    render(<AgendaView />);
    const list = await screen.findByRole('listbox');
    await screen.findByText(/Planung/);
    invalidations = 0;
    fireEvent.keyDown(list, { key: 'd', ctrlKey: true });
    await screen.findByRole('dialog', { name: 'Trotzdem?' });
    expect(broughtBy(invokeMock.mock.calls)).toEqual([]);
    fireEvent.click(screen.getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(announced).toEqual(['Dupliziert.']));
    expect(broughtBy(invokeMock.mock.calls)).toMatchObject([
      { event_id: 'ev-1', way: 'duplicate' },
    ]);
    expect(invalidations).toBe(1);
  });
});
