import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import '../api/host';
import type { Calendar, CalendarEvent } from '../api/types';
import { saved, savedBy } from '../testing/saving';

/**
 * Saving an event into another calendar. What the core makes of it, and what it asks first, is
 * tested in `host_core::event_edit`: here is what the form hands over, and the one refusal it
 * says itself.
 */

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
invokeMock.mockImplementation(async (command: string, payload?: unknown) => {
  if (command === 'save_event') return saved(payload);
  if (command === 'calendar_current_user_email' || command === 'get_user_pref') return null;
  return [];
});

const CALENDARS: Calendar[] = [
  { id: 'cal-work', name: 'Arbeit', read_only: false, account_id: 'acc-ews' } as unknown as Calendar,
  { id: 'cal-home', name: 'Privat', read_only: false, account_id: 'acc-icloud' } as unknown as Calendar,
];

/** Mondays at 09:00 UTC from 2 November, four times. */
const SERIES: CalendarEvent = {
  id: 'M:series|CK',
  calendar_id: 'cal-work',
  title: 'Teamrunde',
  description: null,
  location: null,
  start: '2026-11-02T09:00:00.000Z',
  end: '2026-11-02T10:00:00.000Z',
  all_day: false,
  recurrence: {
    rrule: 'FREQ=WEEKLY;BYDAY=MO;COUNT=4',
    exceptions: ['2026-11-09T09:00:00.000Z', '2026-11-16T09:00:00.000Z'],
  },
  tzid: 'Europe/Berlin',
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;
const STORE = {
  calendars: CALENDARS as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-work', 'cal-home']),
};
const DIALOG_STATE = { openEventGroupCarry: () => {} };
const announce = () => {};

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  for (const calendar of CALENDARS) delete (calendar as { time_zones?: unknown }).time_zones;
});

const sent = () => savedBy(invokeMock.mock.calls);

describe('EventDialog → saved into another calendar', () => {
  it('hands over the calendar picked, beside what the editor was opened on', async () => {
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={SERIES} />
      </StrictMode>,
    );
    const picker = await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$/i }));
    await waitFor(() => expect(sent()).toHaveLength(1));
    const { opened, edited } = sent()[0];
    expect(opened).toMatchObject({ shown: SERIES, occurrence: null, scope: 'series' });
    expect(edited).toMatchObject({
      calendar_id: 'cal-home',
      tzid: 'Europe/Berlin',
      repeat: { rrule: SERIES.recurrence?.rrule, set: null, clock: null, answer: null },
    });
  });
});

describe('EventDialog → a single moved into a calendar that cannot store its zone (E4, 139a)', () => {
  it('says so after the end time and refuses the save, untouched as it is', async () => {
    (CALENDARS[1] as { time_zones?: unknown }).time_zones = ['Europe/Berlin'];
    const single = {
      ...SERIES,
      id: 'ev-ny',
      recurrence: null,
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent;
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={single} />
      </StrictMode>,
    );
    const picker = await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    const refusal =
      'Dieser Kalender kann die Zeitzone New York nicht speichern. Wähle eine andere Zeitzone oder einen anderen Kalender.';
    expect(screen.getByDisplayValue(refusal)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /^speichern$/i }));
    expect((await screen.findByRole('alert')).textContent).toBe(refusal);
    expect(sent()).toHaveLength(0);
    // The advice taken: "this calendar" no longer means the one picked now.
    fireEvent.change(picker, { target: { value: 'cal-work' } });
    expect(screen.queryByRole('alert')).toBeNull();
  });
});
