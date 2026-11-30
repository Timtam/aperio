import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Account, Calendar, CalendarEvent } from '../api/types';

/**
 * Someone else's meeting dropped on another calendar in the sidebar asks
 * first (Toni, 2026-11-30: "Einladung verschieben"). The question is opened
 * from a row inside the sidebar's tree; its keys belong to the question, not
 * to the tree (review round 1: Enter on "Verschieben" toggled the focused
 * row and never pressed the button).
 */

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const ACCOUNTS = [
  { id: 'acc-ews', adapter_kind: 'ews', display_name: 'Exchange', config_json: '{}' },
  { id: 'acc-icloud', adapter_kind: 'icloud', display_name: 'iCloud', config_json: '{}' },
] as unknown as Account[];
const CALENDARS = [
  {
    id: 'cal-work',
    name: 'Arbeit',
    read_only: false,
    account_id: 'acc-ews',
    invitations_reply_only: true,
    color: null,
    color_label: null,
  },
  {
    id: 'cal-home',
    name: 'Privat',
    read_only: false,
    account_id: 'acc-icloud',
    color: null,
    color_label: null,
  },
] as unknown as Calendar[];

/** Someone else's meeting, in the Exchange calendar. */
const INVITATION = {
  id: 'ev-inv',
  calendar_id: 'cal-work',
  title: 'Quartalsrunde',
  description: null,
  location: null,
  start: '2026-12-14T09:00:00.000Z',
  end: '2026-12-14T10:00:00.000Z',
  all_day: false,
  recurrence: null,
  color_label: null,
  reminders: [],
  attendees: ['me@example.com', 'boss@example.com'],
  organized_elsewhere: true,
} as unknown as CalendarEvent;

const hooks = vi.hoisted(() => ({
  store: {} as Record<string, unknown>,
  dialogs: {} as Record<string, unknown>,
  expansion: { isExpanded: () => true, setExpanded: () => {} },
  showCompleted: { shouldShow: () => false, toggle: () => {} },
  view: { focusedCalendarId: null, enterFocus: () => {}, exitFocus: () => {} },
  errors: { errorsByAccount: new Map() },
}));
const toggles = {
  toggleCalendar: vi.fn(),
  toggleTaskList: vi.fn(),
  toggleContactList: vi.fn(),
};
hooks.store = {
  accounts: ACCOUNTS,
  refreshAccounts: () => Promise.resolve(),
  calendars: CALENDARS,
  selectedCalendarIds: new Set(['cal-work', 'cal-home']),
  refreshCalendars: () => Promise.resolve(),
  taskLists: [],
  selectedTaskListIds: new Set(),
  refreshTaskLists: () => Promise.resolve(),
  contactLists: [],
  selectedContactListIds: new Set(),
  refreshContactLists: () => Promise.resolve(),
  colorLabels: [],
  ...toggles,
};
hooks.dialogs = {
  openSettings: () => {},
  openTaskMembers: () => {},
  openSectionDialog: () => {},
  invalidateData: () => {},
  stepWriteWait: () => undefined,
};
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => hooks.store }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => hooks.dialogs }));
vi.mock('../state/useSidebarExpansion', () => ({ useSidebarExpansion: () => hooks.expansion }));
vi.mock('../state/useTaskListShowCompleted', () => ({
  useTaskListShowCompleted: () => hooks.showCompleted,
}));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => hooks.view }));
vi.mock('../state/useRefreshErrors', () => ({ useRefreshErrors: () => hooks.errors }));
vi.mock('./accountsNeedingConnect', () => ({
  fetchAccountsNeedingConnect: () => Promise.resolve([]),
}));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockReset();
  Object.values(toggles).forEach((fn) => fn.mockClear());
});

async function dropOnPrivat() {
  // Which kinds hold data stays unanswered: the tree keeps every account.
  invokeMock.mockImplementation(() => new Promise(() => {}));
  const { Sidebar } = await import('./Sidebar');
  render(<Sidebar collapsed={false} />);
  const row = (await screen.findAllByRole('treeitem')).find((el) =>
    (el.textContent ?? '').includes('Privat'),
  );
  expect(row).toBeTruthy();
  const payload = JSON.stringify(INVITATION);
  const dataTransfer = {
    types: ['application/aperio-event'],
    getData: (type: string) => (type === 'application/aperio-event' ? payload : ''),
  };
  await act(async () => {
    fireEvent.drop(row!, { dataTransfer });
  });
  return screen.findByRole('dialog', { name: 'Einladung verschieben?' });
}

describe('Sidebar → dropping someone else’s meeting on another calendar', () => {
  it('asks before moving it, and writes nothing yet', async () => {
    const question = await dropOnPrivat();
    expect(question.textContent).toMatch(/Quartalsrunde/);
    expect(invokeMock.mock.calls.some(([command]) => command === 'create_event')).toBe(false);
  });

  it('leaves Enter and Space on the question’s buttons to the buttons, not the tree', async () => {
    const question = await dropOnPrivat();
    for (const name of ['Abbrechen', 'Verschieben']) {
      const button = within(question).getByRole('button', { name });
      for (const key of ['Enter', ' ']) {
        // Not cancelled: the button's own activation still happens.
        expect(fireEvent.keyDown(button, { key })).toBe(true);
      }
    }
    // And no row of the tree was switched on or off while answering.
    for (const fn of Object.values(toggles)) expect(fn).not.toHaveBeenCalled();
  });

  it('moves once the answer is yes', async () => {
    const question = await dropOnPrivat();
    fireEvent.click(within(question).getByRole('button', { name: 'Verschieben' }));
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.some(([command]) =>
          ['create_event', 'move_event', 'update_event'].includes(command as string),
        ),
      ).toBe(true),
    );
  });

  it('writes nothing on Abbrechen', async () => {
    const question = await dropOnPrivat();
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Einladung verschieben?' })).toBeNull(),
    );
    expect(invokeMock.mock.calls.some(([command]) => command === 'create_event')).toBe(false);
  });
});
