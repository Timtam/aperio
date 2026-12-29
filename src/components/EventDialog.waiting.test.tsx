import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { anEvent } from '../testing/pendingChanges';

/** The event editor where the provider cannot be reached: a change of the whole
 *  event and its deletion wait, and the editor says so. A save that something is
 *  asked after goes out at once or fails. */

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  announced: [] as string[],
  groups: [] as unknown[],
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
const STORE = {
  calendars: [
    { id: 'cal-1', name: 'Privat', read_only: false, account_id: 'google' },
    { id: 'cal-2', name: 'Verein', read_only: false, account_id: 'google' },
  ] as unknown as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-1', 'cal-2']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry: vi.fn() };
const REMINDERS = { getDefaultsFor: () => [] };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => void h.announced.push(message),
}));
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => REMINDERS,
}));
vi.mock('../state/useTitleSuggestions', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../state/useTitleSuggestions')>()),
  useTitleSuggestions: () => [],
}));

beforeEach(() => {
  h.announced = [];
  h.groups = [];
  DIALOG_STATE.openEventGroupCarry.mockClear();
  h.invoke.mockReset().mockImplementation((command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case 'list_accounts':
        return Promise.resolve([
          { id: 'google', display_name: 'Google' },
          { id: 'webex', display_name: 'Webex', kind_short_name: 'Webex' },
        ]);
      case 'event_groups_for_events':
        return Promise.resolve(h.groups);
      case 'get_series_rows':
        return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
      case 'update_event': {
        const event = args?.event as CalendarEvent;
        return Promise.resolve({ ...event, pending: 'not_sent' });
      }
      case 'detach_occurrence': {
        const { event } = args?.detach as { event: { may_wait?: boolean } };
        return Promise.resolve({ ...event, id: 'new', pending: event.may_wait ? 'not_sent' : null });
      }
      case 'get_event_by_id':
        return Promise.resolve(series());
      case 'calendar_current_user_email':
      case 'get_user_pref':
        return Promise.resolve(null);
      default:
        return Promise.resolve([]);
    }
  });
});
afterEach(() => {
  document.body.innerHTML = '';
});

const series = () =>
  anEvent({ recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] } as CalendarEvent['recurrence'] });
/** The occurrence a week later, with a row of its own: an hour later than the others. */
function occurrence(): CalendarEvent {
  const slot = new Date(2026, 11, 31, 9, 30).toISOString().replace('.000Z', 'Z');
  return anEvent({
    id: `event-1::rid::${slot}`,
    start: new Date(2026, 11, 31, 10, 30).toISOString(),
    end: new Date(2026, 11, 31, 11, 30).toISOString(),
  });
}

const GROUP = {
  id: 'g1',
  members: [
    { calendar_id: 'cal-1', event_id: 'event-1' },
    { calendar_id: 'cal-2', event_id: 'other' },
  ],
};

async function open(event: CalendarEvent) {
  const onClose = vi.fn();
  const { EventDialog } = await import('./EventDialog');
  render(<EventDialog isOpen onClose={onClose} event={event} />);
  await screen.findByRole('combobox', { name: /^kalender$/i }, { timeout: 8000 });
  return onClose;
}

/** Give it another title and save; what went out beside the event. */
async function save(onClose: ReturnType<typeof vi.fn>) {
  const title = screen.getByRole('combobox', { name: /^titel$/i });
  fireEvent.change(title, { target: { value: 'Kieferorthopäde' } });
  fireEvent.click(screen.getByRole('button', { name: /^speichern$/i }));
  await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  const sent = h.invoke.mock.calls.filter(([command]) => command === 'update_event');
  expect(sent).toHaveLength(1);
  return sent[0][1] as { event: CalendarEvent; before: CalendarEvent };
}

describe('an event with a pending change in its editor', () => {
  it('says it in a sentence', async () => {
    await open(anEvent({ pending: 'deleting' }));
    const note = screen.getByLabelText(/^Du hast diesen Termin gelöscht\. .* bleibt er bestehen\.$/);
    expect(note).toHaveAttribute('tabindex', '0');
  });

  it('is saved on this device where the provider cannot take it now', async () => {
    const event = anEvent();
    const onClose = await open(event);
    expect(screen.getByText('Benachrichtigungston')).toBeInTheDocument();
    const sent = await save(onClose);
    expect(sent).toMatchObject({ event: { title: 'Kieferorthopäde' }, before: event });
    expect(h.announced).toEqual([expect.stringMatching(/„Kieferorthopäde.*\. Wartet\.$/)]);
  });

  it('waits where a group holds it too, whose other events are asked about', async () => {
    h.groups = [GROUP];
    await open(anEvent());
    const title = screen.getByRole('combobox', { name: /^titel$/i });
    fireEvent.change(title, { target: { value: 'Kieferorthopäde' } });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$/i }));
    await waitFor(() => expect(DIALOG_STATE.openEventGroupCarry).toHaveBeenCalledTimes(1));
    expect(h.announced).toEqual([expect.stringMatching(/ Wartet\.$/)]);
  });

  it('waits in another calendar as well', async () => {
    const onClose = await open(anEvent());
    fireEvent.change(screen.getByRole('combobox', { name: /^kalender$/i }), {
      target: { value: 'cal-2' },
    });
    const sent = await save(onClose);
    expect(sent.event.calendar_id).toBe('cal-2');
    expect(h.announced[0]).toMatch(/ Wartet\.$/);
  });

  it('waits there while it is not created yet, too', async () => {
    const event = anEvent({ id: 'aperio-new-1', was: 'aperio-new-1', pending: 'not_sent' });
    const onClose = await open(event);
    // Its sound is kept by the event's id, which it does not have yet.
    expect(screen.queryByText('Benachrichtigungston')).toBeNull();
    fireEvent.change(screen.getByRole('combobox', { name: /^kalender$/i }), {
      target: { value: 'cal-2' },
    });
    const sent = await save(onClose);
    expect(sent.event.calendar_id).toBe('cal-2');
    expect(h.announced[0]).toMatch(/ Wartet\.$/);
  });

  it('saves one occurrence of a series on this device as well', async () => {
    const event = occurrence();
    const onClose = await open(event);
    const sent = await save(onClose);
    expect(sent).toMatchObject({ event: { id: event.id, title: 'Kieferorthopäde' }, before: event });
    expect(h.announced).toEqual([expect.stringMatching(/ Wartet\.$/)]);
  });

  it('lets one that becomes an event of its own wait, in a group too', async () => {
    const detaches = async (onClosed: () => void) => {
      const title = screen.getByRole('combobox', { name: /^titel$/i });
      fireEvent.change(title, { target: { value: 'Kieferorthopäde' } });
      fireEvent.change(screen.getByRole('combobox', { name: /^kalender$/i }), {
        target: { value: 'cal-2' },
      });
      fireEvent.click(screen.getByRole('button', { name: /^speichern$/i }));
      await waitFor(onClosed);
      const sent = h.invoke.mock.calls.filter(([command]) => command === 'detach_occurrence');
      return sent.map(([, { detach }]) => detach.event.may_wait);
    };
    const onClose = await open(occurrence());
    expect(await detaches(() => expect(onClose).toHaveBeenCalledTimes(1))).toEqual([true]);
    expect(h.announced).toEqual([expect.stringMatching(/ Wartet\.$/)]);

    cleanup();
    h.invoke.mockClear();
    h.groups = [GROUP];
    await open(occurrence());
    const { openEventGroupCarry } = DIALOG_STATE;
    expect(await detaches(() => expect(openEventGroupCarry).toHaveBeenCalled())).toEqual([true]);
  });
});
