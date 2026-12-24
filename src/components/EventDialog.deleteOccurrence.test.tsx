import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';

/** Deleting from the editor an occurrence that was changed on its own: a row the
 *  provider sent, which names its series and no rule. It takes only what "Apply to"
 *  says, like an occurrence nobody changed. */

const { invoke, stored } = vi.hoisted(() => ({
  invoke: vi.fn(),
  stored: { series: null as unknown },
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS = [
  { id: 'cal-1', name: 'Privat', read_only: false, account_id: 'caldav' },
  {
    id: 'cal-icloud',
    name: 'iCloud',
    read_only: false,
    account_id: 'icloud',
    supports_scheduling: true,
    always_notifies_attendees: true,
    invitations_reply_only: true,
    notifier_name: 'iCloud',
  },
] as unknown as Calendar[];
const STORE = {
  calendars: CALENDARS,
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-1', 'cal-icloud']),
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

const SLOT = '2026-11-16T09:00:00Z';
const SERIES = {
  id: 'series',
  calendar_id: 'cal-1',
  title: 'Yoga',
  description: null,
  location: null,
  start: '2026-11-09T09:00:00Z',
  end: '2026-11-09T10:00:00Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
  tzid: null,
  color_label: null,
  reminders: [],
  attendees: [],
  attendee_responses: [],
} as unknown as CalendarEvent;
const CHANGED = {
  ...SERIES,
  id: `series::rid::${SLOT}`,
  start: '2026-11-16T11:00:00Z',
  end: '2026-11-16T12:00:00Z',
  recurrence: null,
} as CalendarEvent;

beforeEach(() => {
  stored.series = SERIES;
  invoke.mockReset().mockImplementation((command: string, args?: { event?: unknown }) => {
    if (command === 'get_event_by_id') return Promise.resolve(stored.series);
    if (command === 'update_event') return Promise.resolve(args?.event);
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
    }
    const nothing = ['get_user_pref', 'calendar_current_user_email', 'delete_event'];
    if ([...nothing, 'add_event_exdate'].includes(command)) return Promise.resolve(null);
    return Promise.resolve([]);
  });
});
type Scope = 'occurrence' | 'this_and_future' | 'series';
async function open(event: CalendarEvent, initialScope?: Scope) {
  const onClose = vi.fn();
  const { EventDialog } = await import('./EventDialog');
  render(<EventDialog isOpen onClose={onClose} event={event} initialScope={initialScope} />);
  await screen.findByRole('button', { name: /^löschen$/i }, { timeout: 8000 });
  return onClose;
}
const pressDelete = () => fireEvent.click(screen.getByRole('button', { name: /^löschen$/i }));

/** What was deleted, or cut. */
const written = () =>
  invoke.mock.calls.flatMap(([command, args]) => {
    if (command === 'delete_event') return [`delete ${args.id}`];
    if (command === 'add_event_exdate') return [`skip ${args.id} on ${args.occurrence}`];
    if (command === 'update_event') return [`cut ${args.event.id}`];
    return [];
  });

describe('deleting a changed occurrence from its editor', () => {
  it.each([undefined, 'occurrence'] as const)('leaves the series alone (%s)', async (scope) => {
    const onClose = await open(CHANGED, scope);
    pressDelete();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(written()).toEqual([expect.stringMatching(/^skip series on 2026-11-16T09:00:00/)]);
  });

  it('with all following ones keeps those before it', async () => {
    const onClose = await open(CHANGED, 'this_and_future');
    pressDelete();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(written()).toEqual(['cut series']);
  });

  it('takes the whole series only where that is what it applies to', async () => {
    const onClose = await open(CHANGED, 'series');
    pressDelete();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(written()).toEqual(['delete series']);
  });

  it('declines only this one of an invitation', async () => {
    const invited = {
      calendar_id: 'cal-icloud',
      attendees: ['Boss <boss@example.net>', 'me@example.com'],
      organizer: 'boss@example.net',
      organized_elsewhere: true,
    };
    stored.series = { ...SERIES, ...invited };
    const onClose = await open({ ...CHANGED, ...invited });
    pressDelete();
    fireEvent.click(await screen.findByRole('button', { name: /^löschen und absagen$/i }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(written()).toEqual([expect.stringMatching(/^skip series on /)]);
  });
});
