import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';

/**
 * An appointment on a calendar Aperio cannot write to (an iCal subscription,
 * a read-only share) opens to be read, like someone else's invitation (77a):
 * the fields as the provider has them, read-only, the reason as the first
 * stop, no Delete, and a save that writes nothing to the provider — only
 * Aperio's own reminders and colour (Toni, 2026-11-23).
 */

const { invokeMock } = vi.hoisted(() => {
  const invokeMock = vi.fn((command: string) => {
    if (command === 'get_event_by_id') return Promise.resolve(null);
    if (command === 'get_user_pref') return Promise.resolve(null);
    if (command === 'calendar_current_user_email') return Promise.resolve(null);
    return Promise.resolve([]);
  });
  return { invokeMock };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const FEED = {
  id: 'cal-feed',
  name: 'Feiertage',
  read_only: true,
  account_id: 'acc-ical',
  // As a read-only Google share says: the calendar could invite, but not
  // from here.
  supports_scheduling: true,
} as unknown as Calendar;

const HOLIDAY = {
  id: 'ev-feed',
  calendar_id: 'cal-feed',
  title: 'Erster Advent',
  description: null,
  location: 'Überall',
  start: '2026-11-29T00:00:00.000Z',
  end: '2026-11-30T00:00:00.000Z',
  all_day: true,
  recurrence: null,
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

const STORE = {
  calendars: [FEED] as Calendar[],
  colorLabels: [{ id: 'blue', name: 'Blau', ad_hoc: false }],
  selectedCalendarIds: new Set(['cal-feed']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry: () => {}, invalidateData: () => {} };
const REMINDERS = { getDefaultsFor: () => [] };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => REMINDERS,
}));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
});

async function open(onClose = vi.fn(), event: CalendarEvent = HOLIDAY) {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={onClose} event={event} />
    </StrictMode>,
  );
  await screen.findByText(/lässt sich nicht bearbeiten|can't be edited/i, undefined, {
    timeout: 8000,
  });
  return onClose;
}

const field = (label: RegExp): HTMLInputElement | HTMLTextAreaElement =>
  screen.getByLabelText(label) as HTMLInputElement | HTMLTextAreaElement;

const save = () => fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));
const calls = (command: string) => invokeMock.mock.calls.filter((call) => call[0] === command);

describe('EventDialog → a calendar Aperio cannot write to', () => {
  it('opens read-only, says why first, and offers no Delete', async () => {
    await open();
    const hint = screen.getByText(/lässt sich nicht bearbeiten|can't be edited/i);
    expect(hint.getAttribute('tabindex')).toBe('0');
    for (const [label, value] of [
      [/^titel$|^title$/i, 'Erster Advent'],
      [/^kalender$|^calendar$/i, 'Feiertage'],
      [/^ort$|^location$/i, 'Überall'],
    ] as [RegExp, string][]) {
      const input = field(label);
      expect(input.readOnly).toBe(true);
      expect(input.value).toBe(value);
    }
    expect(screen.queryByRole('button', { name: /^löschen$|^delete$/i })).toBeNull();
    expect(document.querySelectorAll('[disabled]')).toHaveLength(0);
  });

  it('saves nothing to the provider', async () => {
    const onClose = await open();
    save();
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(calls('update_event')).toHaveLength(0);
    // Nor a colour nobody chose: a save that only added a reminder must not
    // set, or clear, the colour (review of the read-only view, 2026-11-29).
    expect(calls('set_event_color')).toHaveLength(0);
  });

  it('saves an appointment the calendar gave no title', async () => {
    // A free/busy share has no titles; its appointments still take a
    // reminder of Aperio's own.
    const onClose = await open(vi.fn(), { ...HOLIDAY, title: '' });
    save();
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(screen.queryByText(/titel ein|enter a title/i)).toBeNull();
  });

  it("shows the calendar's own reminders to read, not to change", async () => {
    await open(vi.fn(), {
      ...HOLIDAY,
      all_day: false,
      start: '2026-11-29T09:00:00.000Z',
      end: '2026-11-29T10:00:00.000Z',
      reminders: [{ kind: { type: 'relative', minutes_before: 15 }, sound: null }],
    } as unknown as CalendarEvent);
    const row = field(/erinnerung 1 vom kalender|reminder 1 from the calendar/i);
    expect(row.readOnly).toBe(true);
    expect(row.value).toMatch(/^15 Minuten vor Beginn$|^15 minutes before the start$/);
    // Nothing to remove: it is the calendar's.
    expect(screen.queryByRole('button', { name: /erinnerung 1 entfernen|remove reminder 1/i }))
      .toBeNull();
  });

  it('offers to notify nobody for a meeting with guests', async () => {
    await open(vi.fn(), {
      ...HOLIDAY,
      attendees: ['ana@example.org'],
      organized_elsewhere: false,
    } as unknown as CalendarEvent);
    expect(screen.queryByRole('checkbox', { name: /teilnehmer benachrichtigen|notify attendees/i }))
      .toBeNull();
  });

  it('says an event of its own repeats on nothing', async () => {
    await open();
    expect(field(/^wiederholung$|^repeat$/i).value).toBe('Keine');
  });

  it('names no repeat for a single change of a series, whose row carries no rule (H18)', async () => {
    // Its series is not read for it: no line, rather than a wrong „Keine“.
    await open(vi.fn(), {
      ...HOLIDAY,
      id: 'ev-feed::rid::2026-11-29T00:00:00Z',
    } as unknown as CalendarEvent);
    expect(screen.queryByLabelText(/^wiederholung$|^repeat$/i)).toBeNull();
  });

  it('writes a colour chosen on a single change under its own id', async () => {
    // A moved occurrence of a feed's series: colours are looked up by exact
    // id, so under the series' id the colour went to every other occurrence.
    const moved = {
      ...HOLIDAY,
      // A provider's single change carries no series_id: that marks an
      // occurrence expanded here.
      id: 'ev-feed::rid::2026-11-29T00:00:00Z',
    } as unknown as CalendarEvent;
    const onClose = await open(vi.fn(), moved);
    fireEvent.change(screen.getByLabelText(/^farb-label$|^colou?r label$/i), { target: { value: 'blue' } });
    save();
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(calls('set_event_color').map((call) => (call as unknown[])[1])).toEqual([
      {
        event_id: 'ev-feed::rid::2026-11-29T00:00:00Z',
        calendar_id: 'cal-feed',
        color_label_id: 'blue',
      },
    ]);
  });
});
