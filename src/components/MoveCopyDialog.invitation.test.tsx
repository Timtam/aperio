import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { MoveCopyDialog } from './MoveCopyDialog';

/**
 * Moving someone else's meeting into another calendar is a copy and a delete
 * (81b): the organizer gets a decline, and the copy has nobody invited. The
 * dialog asks on Move, before anything is written; a copy asks nothing
 * (Toni, 2026-11-30: "Einladung verschieben").
 */

const { invokeMock, announced } = vi.hoisted(() => {
  const announced: string[] = [];
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'create_event') {
      const request = (payload as { request: Record<string, unknown> }).request;
      return Promise.resolve({ ...request, id: 'copy-1' });
    }
    if (command === 'update_event') {
      return Promise.resolve((payload as { event: Record<string, unknown> }).event);
    }
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
    }
    return Promise.resolve([]);
  });
  return { invokeMock, announced };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS = [
  {
    id: 'cal-work',
    name: 'Arbeit',
    read_only: false,
    account_id: 'acc-ews',
    invitations_reply_only: true,
  },
  { id: 'cal-home', name: 'Privat', read_only: false, account_id: 'acc-icloud' },
] as unknown as Calendar[];
const STORE = {
  calendars: CALENDARS,
  taskLists: [],
  selectedCalendarIds: new Set(['cal-work', 'cal-home']),
  selectedTaskListIds: new Set<string>(),
  sectionsByList: {},
  sectionsWritten: {},
  sectionsReadFailure: {},
  loadSections: () => Promise.resolve(),
};
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({
  useViewState: () => ({ showHiddenCalendarTargets: false, showHiddenTaskListTargets: false }),
}));
vi.mock('../state/useTasks', () => ({ useTasks: () => ({ tasks: [] }) }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: () => {} }),
}));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => {
    announced.push(message);
  },
}));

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

const writes = () =>
  invokeMock.mock.calls.filter((c) => c[0] === 'update_event' || c[0] === 'create_event');

function open(event: CalendarEvent = INVITATION, mode: 'move' | 'copy' = 'move') {
  render(
    <div id="app-root">
      <MoveCopyDialog
        isOpen
        onClose={() => {}}
        target={{ kind: 'event', event, defaultMode: mode }}
      />
    </div>,
  );
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  announced.length = 0;
});

describe('MoveCopyDialog → someone else’s meeting', () => {
  it('asks on Move before writing anything, and writes nothing on Abbrechen', async () => {
    open();
    const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
    const question = await screen.findByRole('dialog', { name: 'Einladung verschieben?' });
    expect(question.textContent).toMatch(
      /„Quartalsrunde“ organisiert jemand anderes\. .*Der Organisator bekommt eine Absage/,
    );
    expect(writes()).toHaveLength(0);
    // The focus starts on the safe answer.
    const cancel = within(question).getByRole('button', { name: 'Abbrechen' });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    fireEvent.click(cancel);
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Einladung verschieben?' })).toBeNull(),
    );
    expect(writes()).toHaveLength(0);
  });

  it('moves once the answer is yes', async () => {
    open();
    const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
    const question = await screen.findByRole('dialog', { name: 'Einladung verschieben?' });
    fireEvent.click(within(question).getByRole('button', { name: 'Verschieben' }));
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(
      (writes()[0][1] as { event: { calendar_id: string } }).event.calendar_id,
    ).toBe('cal-home');
  });

  it('copies without asking, and no longer warns in a sentence', async () => {
    open(INVITATION, 'copy');
    const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    expect(document.body.textContent).not.toMatch(/Beim Verschieben wird deine Kopie gelöscht/);
    fireEvent.click(screen.getByRole('button', { name: /^kopieren$/i }));
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(screen.queryByRole('dialog', { name: 'Einladung verschieben?' })).toBeNull();
  });
});
