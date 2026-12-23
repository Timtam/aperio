import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { MoveCopyDialog } from './MoveCopyDialog';

/**
 * A move or copy into a calendar that cannot store the event's zones is
 * refused before anything is asked or written (DESIGN-event-time-zone.md,
 * 3.4, K2): the dialog stays open, says the zone and the way out on its error
 * line, and takes another calendar. A calendar without zones takes the event
 * without them (K7).
 */

const { invokeMock, announced, master } = vi.hoisted(() => {
  const announced: string[] = [];
  const master: { row: unknown; wait: Promise<unknown> | null } = { row: null, wait: null };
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
      return Promise.resolve({ series: event, rows: [] });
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
  { id: 'cal-home', name: 'Privat', read_only: false, account_id: 'acc-icloud' },
  // An Exchange-like list of zones without New York, which also does not
  // keep a reminder after the start.
  {
    id: 'cal-berlin',
    name: 'Büro Berlin',
    read_only: false,
    account_id: 'acc-ews',
    time_zones: ['Europe/Berlin'],
    end_zone: true,
    reminder_capabilities: { after_start: false, before_end: false },
  },
  // Keeps a start's zone only, as an iPhone calendar does.
  { id: 'cal-phone', name: 'iPhone', read_only: false, account_id: 'acc-device', end_zone: false },
  // Stores no zone at all (a plugin's "none").
  { id: 'cal-plain', name: 'Schlicht', read_only: false, account_id: 'acc-plugin', time_zones: 'none' },
] as unknown as Calendar[];
const STORE = {
  calendars: CALENDARS,
  taskLists: [],
  selectedCalendarIds: new Set(['cal-home', 'cal-berlin', 'cal-phone', 'cal-plain']),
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

/** One's own appointment in New York, with a reminder 10 minutes after its
 *  start that the Berlin calendar would not keep. */
const NEW_YORK = {
  id: 'ev-ny',
  calendar_id: 'cal-home',
  title: 'Messe',
  description: null,
  location: null,
  start: '2026-12-14T14:00:00.000Z',
  end: '2026-12-14T15:00:00.000Z',
  all_day: false,
  recurrence: null,
  tzid: 'America/New_York',
  end_tzid: 'America/New_York',
  color_label: null,
  reminders: [{ kind: { type: 'relative', minutes_before: -10 }, sound: null }],
  attendees: [],
  organized_elsewhere: false,
} as unknown as CalendarEvent;

const writes = () =>
  invokeMock.mock.calls.filter(
    (c) => c[0] === 'update_event' || c[0] === 'create_event' || c[0] === 'add_event_exdate',
  );

function open(event: CalendarEvent, mode: 'move' | 'copy', onClose: () => void = () => {}) {
  render(
    <div id="app-root">
      <MoveCopyDialog isOpen onClose={onClose} target={{ kind: 'event', event, defaultMode: mode }} />
    </div>,
  );
}

async function submitInto(calendarId: string, mode: 'move' | 'copy') {
  const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
  fireEvent.change(picker, { target: { value: calendarId } });
  fireEvent.click(screen.getByRole('button', { name: mode === 'move' ? /^verschieben$/i : /^kopieren$/i }));
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  announced.length = 0;
});

describe('MoveCopyDialog → a calendar that cannot store the zone (K2)', () => {
  for (const mode of ['move', 'copy'] as const) {
    it(`says it on ${mode}, before the reminders question, writes nothing and stays open`, async () => {
      const onClose = vi.fn();
      open(NEW_YORK, mode, onClose);
      await submitInto('cal-berlin', mode);
      const line = await screen.findByRole('alert');
      expect(line.textContent).toBe(
        'Dieser Kalender kann die Zeitzone New York nicht speichern. Wähle einen anderen Kalender oder ändere die Zeitzone im Termin.',
      );
      // Nothing asked: the reminder the calendar would not keep is not the
      // question while the zone stops the move.
      expect(screen.queryByRole('dialog', { name: /^Trotzdem/ })).toBeNull();
      expect(writes()).toHaveLength(0);
      expect(onClose).not.toHaveBeenCalled();
      expect(screen.getByRole('combobox')).toBeTruthy();
    });
  }

  it('takes another calendar once it is chosen', async () => {
    const onClose = vi.fn();
    open({ ...NEW_YORK, reminders: [] } as unknown as CalendarEvent, 'move', onClose);
    await submitInto('cal-berlin', 'move');
    await screen.findByRole('alert');
    // The line spoke of the calendar picked before: another pick takes it away.
    fireEvent.change(screen.getByRole('combobox'), { target: { value: 'cal-phone' } });
    expect(screen.queryByRole('alert')).toBeNull();
    await submitInto('cal-phone', 'move');
    await waitFor(() => expect(writes()).toHaveLength(1));
    const written = (writes()[0][1] as { event: CalendarEvent }).event;
    expect(written.calendar_id).toBe('cal-phone');
    expect({ tzid: written.tzid, end_tzid: written.end_tzid }).toEqual({
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
    expect(screen.queryByRole('alert')).toBeNull();
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('says an end on another clock where the calendar keeps none of its own (T4)', async () => {
    const flight = { ...NEW_YORK, tzid: 'Europe/Berlin', reminders: [] } as unknown as CalendarEvent;
    open(flight, 'copy');
    await submitInto('cal-phone', 'copy');
    const line = await screen.findByRole('alert');
    expect(line.textContent).toBe(
      'Dieser Kalender behält für das Ende keine eigene Zeitzone. Wähle einen anderen Kalender oder gib im Termin Beginn und Ende dieselbe Zeitzone.',
    );
    expect(writes()).toHaveLength(0);
  });

  it("judges the series' head, not the occurrence the dialog was opened from", async () => {
    // The series stands in New York; this occurrence was changed to Berlin.
    master.row = { ...NEW_YORK, id: 'ev-series', recurrence: { rrule: 'FREQ=WEEKLY' }, reminders: [] };
    const changed = {
      ...NEW_YORK,
      id: 'ev-series::rid::20261214T140000Z',
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
      reminders: [],
    } as unknown as CalendarEvent;
    try {
      open(changed, 'copy');
      const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
      fireEvent.change(picker, { target: { value: 'cal-berlin' } });
      fireEvent.click(screen.getByRole('radio', { name: 'Gesamte Serie' }));
      fireEvent.click(screen.getByRole('button', { name: /^kopieren$/i }));
      expect((await screen.findByRole('alert')).textContent).toMatch(/Zeitzone New York/);
      expect(writes()).toHaveLength(0);
      // Only this occurrence, on its own Berlin zone, goes.
      fireEvent.click(screen.getByRole('radio', { name: 'Nur diesen Termin' }));
      fireEvent.click(screen.getByRole('button', { name: /^kopieren$/i }));
      await waitFor(() => expect(writes()).toHaveLength(1));
      const request = (writes()[0][1] as { request: CalendarEvent }).request;
      expect({ tzid: request.tzid, end_tzid: request.end_tzid }).toEqual({
        tzid: 'Europe/Berlin',
        end_tzid: 'Europe/Berlin',
      });
    } finally {
      master.row = null;
    }
  });
});

describe('MoveCopyDialog → a series whose zone its provider changed since the last refresh', () => {
  it('says it on the error line, and stays open', async () => {
    // The row Aperio holds stands in Berlin; read whole for the copy, the
    // series stands in New York.
    const head = { ...NEW_YORK, id: 'ev-series', recurrence: { rrule: 'FREQ=WEEKLY' }, reminders: [] };
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((command: string, payload?: unknown) => {
      if (command === 'get_event_by_id') {
        return Promise.resolve({ ...head, tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
      }
      if (command === 'get_whole_series') return Promise.resolve({ series: head, rows: [] });
      return base(command, payload);
    });
    const onClose = vi.fn();
    try {
      open({ ...head, id: 'ev-series@2026-12-21T14:00:00.000Z', series_id: 'ev-series' } as unknown as CalendarEvent, 'copy', onClose);
      const picker = (await screen.findByRole('combobox')) as HTMLSelectElement;
      fireEvent.change(picker, { target: { value: 'cal-berlin' } });
      fireEvent.click(screen.getByRole('radio', { name: 'Gesamte Serie' }));
      fireEvent.click(screen.getByRole('button', { name: /^kopieren$/i }));
      const line = await screen.findByRole('alert');
      expect(line.textContent).toBe(
        'Dieser Kalender kann die Zeitzone New York nicht speichern. Wähle einen anderen Kalender oder ändere die Zeitzone im Termin.',
      );
      expect(writes()).toHaveLength(0);
      expect(onClose).not.toHaveBeenCalled();
    } finally {
      invokeMock.mockImplementation(base);
    }
  });
});

describe('MoveCopyDialog → a calendar without zones (K7)', () => {
  it('copies the event without its zone, and says nothing about it', async () => {
    open({ ...NEW_YORK, reminders: [] } as unknown as CalendarEvent, 'copy');
    await submitInto('cal-plain', 'copy');
    await waitFor(() => expect(writes()).toHaveLength(1));
    const request = (writes()[0][1] as { request: CalendarEvent }).request;
    expect({ tzid: request.tzid, end_tzid: request.end_tzid }).toEqual({ tzid: null, end_tzid: null });
    expect(screen.queryByRole('alert')).toBeNull();
  });
});
