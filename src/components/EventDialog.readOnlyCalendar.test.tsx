import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import '../api/host';
import type { Calendar, CalendarEvent } from '../api/types';
import { saved, savedBy } from '../testing/saving';

/**
 * An appointment on a calendar Aperio cannot write to (an iCal subscription,
 * a read-only share) opens to be read, like someone else's invitation (77a):
 * the fields as the provider has them, read-only, the reason as the first
 * stop, no Delete. A save hands over what it is, and the core writes what Aperio
 * keeps itself (Toni, 2026-11-23; `host_core::event_edit`).
 */

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const NOTHING = ['get_event_by_id', 'get_user_pref', 'calendar_current_user_email'];
invokeMock.mockImplementation(async (command: string, payload?: unknown) => {
  if (command === 'save_event') return saved(payload);
  return NOTHING.includes(command) ? null : [];
});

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
const DIALOG_STATE = { invalidateData: () => {} };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));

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
const sent = () => savedBy(invokeMock.mock.calls)[0];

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

  it('is saved as what was opened, with the colour it has', async () => {
    const onClose = await open();
    save();
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    const { start, end } = HOLIDAY;
    expect(sent()).toMatchObject({
      opened: { shown: HOLIDAY, scope: 'series' },
      edited: { start, end, color_label: null },
    });
    expect(sent().edited.tzid ?? null).toBeNull();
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

  it('hands over a single change under its own id, with the colour chosen on it', async () => {
    // A moved occurrence of a feed's series: colours are looked up by exact
    // id, so under the series' id the colour would go to every other occurrence.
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
    expect(sent()).toMatchObject({
      opened: { shown: { id: moved.id, calendar_id: 'cal-feed' } },
      edited: { color_label: 'blue' },
    });
  });
});
