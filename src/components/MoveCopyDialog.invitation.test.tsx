import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { MoveCopyDialog } from './MoveCopyDialog';

/**
 * Moving someone else's meeting into another calendar is a copy and a delete
 * (81b): the organizer gets a decline, and the copy has nobody invited. The
 * dialog asks on Move, before anything is written; a copy asks nothing
 * (Toni, 2026-11-30: "Einladung verschieben").
 */

const { invokeMock, announced, master } = vi.hoisted(() => {
  const announced: string[] = [];
  const master: { row: unknown; wait: Promise<unknown> | null; rows: unknown[] } = {
    row: null,
    wait: null,
    rows: [],
  };
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'get_event_by_id') return master.wait ?? Promise.resolve(master.row);
    if (command === 'create_event') {
      const request = (payload as { request: Record<string, unknown> }).request;
      return Promise.resolve({ ...request, id: 'copy-1' });
    }
    if (command === 'update_event') {
      return Promise.resolve((payload as { event: Record<string, unknown> }).event);
    }
    if (command === 'get_whole_series') {
      const { event } = payload as { event: unknown };
      return Promise.resolve({ series: event, rows: master.rows });
    }
    return Promise.resolve([]);
  });
  return { invokeMock, announced, master };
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
  {
    id: 'cal-google',
    name: 'Google',
    read_only: false,
    account_id: 'acc-google',
    reminder_capabilities: { after_start: false, before_end: false },
  },
] as unknown as Calendar[];
const STORE = {
  calendars: CALENDARS,
  taskLists: [],
  selectedCalendarIds: new Set(['cal-work', 'cal-home', 'cal-google']),
  selectedTaskListIds: new Set<string>(),
  sectionsByList: {},
  sectionsWritten: {},
  sectionsReadFailure: {},
  loadSections: () => Promise.resolve(),
  needSections: () => {},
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

const WRITES = ['update_event', 'create_event', 'detach_occurrence'];
const writes = () => invokeMock.mock.calls.filter((c) => WRITES.includes(String(c[0])));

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

/** An appointment of one's own with a reminder 10 minutes after the start,
 *  which Google does not keep (review round 5). */
const WITH_AFTER_START = {
  ...INVITATION,
  id: 'ev-own',
  calendar_id: 'cal-home',
  title: 'Zahnarzt',
  attendees: [],
  organized_elsewhere: false,
  reminders: [{ kind: { type: 'relative', minutes_before: -10 }, sound: null }],
} as unknown as CalendarEvent;

describe('MoveCopyDialog → reminders the target calendar does not keep', () => {
  it('asks on Move, writes nothing on Abbrechen, and moves on yes', async () => {
    open(WITH_AFTER_START);
    const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
    fireEvent.change(picker, { target: { value: 'cal-google' } });
    fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
    let question = await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
    expect(question.textContent).toMatch(/Eine Erinnerung nach Beginn käme in „Google“ nicht an/);
    expect(writes()).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Trotzdem verschieben?' })).toBeNull(),
    );
    expect(writes()).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
    question = await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
    fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem verschieben' }));
    await waitFor(() => expect(writes()).toHaveLength(1));
  });

  it('asks on Copy as a copy', async () => {
    open(WITH_AFTER_START, 'copy');
    const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
    fireEvent.change(picker, { target: { value: 'cal-google' } });
    fireEvent.click(screen.getByRole('button', { name: /^kopieren$/i }));
    const question = await screen.findByRole('dialog', { name: 'Trotzdem kopieren?' });
    fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem kopieren' }));
    await waitFor(() => expect(writes()).toHaveLength(1));
  });
});

describe('MoveCopyDialog → the whole series from a changed occurrence', () => {
  // The series keeps "10 minutes after the start"; this one occurrence was
  // changed and has none of its own (review round 6).
  const SERIES = {
    ...WITH_AFTER_START,
    id: 'ev-series',
    title: 'Teamrunde',
    recurrence: { rrule: 'FREQ=WEEKLY' },
  } as unknown as CalendarEvent;
  const CHANGED = {
    ...SERIES,
    id: 'ev-series::rid::20261214T090000Z',
    recurrence: null,
    reminders: [],
  } as unknown as CalendarEvent;

  it("asks about the series' reminders, which the move writes", async () => {
    master.row = SERIES;
    try {
      open(CHANGED);
      const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
      fireEvent.change(picker, { target: { value: 'cal-google' } });
      fireEvent.click(screen.getByRole('radio', { name: 'Gesamte Serie' }));
      fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
      const question = await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
      expect(question.textContent).toMatch(/Eine Erinnerung nach Beginn käme in „Google“ nicht an/);
      expect(writes()).toHaveLength(0);
    } finally {
      master.row = null;
    }
  });

  const wholeReads = () => invokeMock.mock.calls.filter((call) => call[0] === 'get_whole_series');

  it('asks how many changed occurrences come back, and writes what it asked about', async () => {
    master.row = { ...SERIES, reminders: [] };
    master.rows = [CHANGED];
    invokeMock.mockClear();
    try {
      open(CHANGED);
      const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
      fireEvent.change(picker, { target: { value: 'cal-google' } });
      fireEvent.click(screen.getByRole('radio', { name: 'Gesamte Serie' }));
      fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
      const question = await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
      expect(question.textContent).toMatch(
        /Ein einzeln geänderter Termin steht in „Google“ wieder zu seiner üblichen Zeit/,
      );
      expect(writes()).toHaveLength(0);
      // Nein keeps the dialog, and nothing is written.
      fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
      await waitFor(() =>
        expect(screen.queryByRole('dialog', { name: 'Trotzdem verschieben?' })).toBeNull(),
      );
      expect(writes()).toHaveLength(0);
      // Asked again, from a read of its own; the yes writes that one.
      fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
      const again = await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
      fireEvent.click(within(again).getByRole('button', { name: 'Trotzdem verschieben' }));
      await waitFor(() => expect(writes()).toHaveLength(1));
      expect(wholeReads().map((call) => (call[1] as { live: boolean }).live)).toEqual([true, true]);
    } finally {
      master.row = null;
      master.rows = [];
    }
  });

  it('speaks of the copy where the series is copied, from what is there', async () => {
    master.row = { ...SERIES, reminders: [], cancelled: true };
    master.rows = [CHANGED, { ...CHANGED, id: 'ev-series::rid::2026-12-21T09:00:00Z' }];
    invokeMock.mockClear();
    try {
      open(CHANGED, 'copy');
      const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
      fireEvent.change(picker, { target: { value: 'cal-google' } });
      fireEvent.click(screen.getByRole('radio', { name: 'Gesamte Serie' }));
      fireEvent.click(screen.getByRole('button', { name: /^kopieren$/i }));
      const question = await screen.findByRole('dialog', { name: 'Trotzdem kopieren?' });
      expect(question.textContent).toMatch(
        /Diese Serie ist abgesagt\. Die Kopie ist eine normale Serie.* 2 einzeln geänderte Termine stehen in der Kopie/,
      );
      expect(wholeReads().map((call) => (call[1] as { live: boolean }).live)).toEqual([false]);
    } finally {
      master.row = null;
      master.rows = [];
    }
  });

  it('writes nothing and says so where the series cannot be read whole', async () => {
    master.row = SERIES;
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((command: string, payload?: unknown) =>
      command === 'get_whole_series'
        ? Promise.reject({ code: 'network', message: 'offline' })
        : base(command, payload),
    );
    try {
      open(CHANGED);
      const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
      fireEvent.change(picker, { target: { value: 'cal-google' } });
      fireEvent.click(screen.getByRole('radio', { name: 'Gesamte Serie' }));
      fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
      expect((await screen.findByRole('alert')).textContent).toMatch(
        /Die Serie „Teamrunde" konnte nicht geladen werden; es wurde nichts geändert/,
      );
      expect(writes()).toHaveLength(0);
    } finally {
      invokeMock.mockImplementation(base);
      master.row = null;
    }
  });

  it("asks nothing about the series' reminders when only this occurrence goes", async () => {
    master.row = SERIES;
    try {
      open(CHANGED);
      const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
      fireEvent.change(picker, { target: { value: 'cal-google' } });
      fireEvent.click(screen.getByRole('radio', { name: 'Nur diesen Termin' }));
      fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
      await waitFor(() => expect(writes().length).toBeGreaterThan(0));
      expect(screen.queryByRole('dialog', { name: 'Trotzdem verschieben?' })).toBeNull();
    } finally {
      master.row = null;
    }
  });

  it('is not closed while it reads what the move writes (review round 7)', async () => {
    let release: (row: unknown) => void = () => {};
    master.wait = new Promise((resolve) => {
      release = resolve;
    });
    const onClose = vi.fn();
    try {
      render(
        <div id="app-root">
          <MoveCopyDialog isOpen onClose={onClose} target={{ kind: 'event', event: CHANGED, defaultMode: 'move' }} />
        </div>,
      );
      const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
      fireEvent.change(picker, { target: { value: 'cal-google' } });
      fireEvent.click(screen.getByRole('radio', { name: 'Gesamte Serie' }));
      fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
      // The series is still being read: Abbrechen and Escape wait for it.
      fireEvent.click(screen.getByRole('button', { name: 'Abbrechen' }));
      fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
      expect(onClose).not.toHaveBeenCalled();
      await act(async () => release(SERIES));
      await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
      expect(writes()).toHaveLength(0);
    } finally {
      master.wait = null;
    }
  });
});
