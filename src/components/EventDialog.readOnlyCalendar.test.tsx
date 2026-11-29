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
  colorLabels: [],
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

async function open(onClose = vi.fn()) {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={onClose} event={HOLIDAY} />
    </StrictMode>,
  );
  await screen.findByText(/lässt sich nicht bearbeiten|can't be edited/i, undefined, {
    timeout: 8000,
  });
  return onClose;
}

const field = (label: RegExp): HTMLInputElement | HTMLTextAreaElement =>
  screen.getByLabelText(label) as HTMLInputElement | HTMLTextAreaElement;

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
    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(false);
  });
});
