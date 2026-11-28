import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';

/**
 * Who sends a meeting's invitations (DESIGN-invitation-file.md, E1, E5, E6):
 * two options under the guests while a meeting gets its first ones, where the
 * calendar offers both. Sending them oneself saves the meeting with
 * `invites_by_file`, asks the provider to tell nobody, hides "Notify
 * attendees", and is remembered for the calendar's next meeting. Once saved
 * with guests, the way stays, and a sentence says which it is.
 */

const { invokeMock, prefs, said } = vi.hoisted(() => {
  const prefs: Record<string, string> = {};
  const said: string[] = [];
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'update_event') {
      return Promise.resolve((payload as { event: unknown }).event);
    }
    if (command === 'create_event') {
      const { request } = payload as { request: Record<string, unknown> };
      return Promise.resolve({ ...request, id: 'S:NEW|CK' });
    }
    if (command === 'calendar_current_user_email') {
      return Promise.resolve('me@example.com');
    }
    if (command === 'get_user_pref') {
      return Promise.resolve(prefs[(payload as { key: string }).key] ?? null);
    }
    if (command === 'set_user_pref') {
      const { key, value } = payload as { key: string; value: string };
      prefs[key] = value;
      return Promise.resolve();
    }
    return Promise.resolve([]);
  });
  return { invokeMock, prefs, said };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const EXCHANGE = {
  id: 'cal-ex',
  name: 'Exchange',
  read_only: false,
  account_id: 'acc-ex',
  supports_scheduling: true,
  always_notifies_attendees: false,
  invitations_reply_only: false,
  invites_by_file: true,
  notifier_name: 'Exchange',
} as unknown as Calendar;

const MEETING = {
  id: 'S:IID|CK',
  calendar_id: 'cal-ex',
  title: 'Planning',
  description: null,
  location: null,
  start: '2026-12-14T09:00:00.000Z',
  end: '2026-12-14T10:00:00.000Z',
  all_day: false,
  recurrence: null,
  color_label: null,
  reminders: [],
  attendees: ['ana@example.org'],
  organized_elsewhere: false,
} as unknown as CalendarEvent;

const STORE = {
  calendars: [EXCHANGE] as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-ex']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const openSendInvitation = vi.fn();
const DIALOG_STATE = {
  openEventGroupCarry: () => {},
  openSendInvitation,
  invalidateData: () => {},
};
const REMINDERS = { getDefaultsFor: () => [] };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (text: string) => said.push(text),
}));
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => REMINDERS,
}));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  openSendInvitation.mockClear();
  said.length = 0;
  for (const key of Object.keys(prefs)) delete prefs[key];
});

/** The editor on a saved meeting. */
async function openSaved(event: CalendarEvent) {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={() => {}} event={event} />
    </StrictMode>,
  );
  await screen.findByText('ana@example.org');
}

/** The editor on a new meeting, its guests filled in from an earlier one. */
async function openNew() {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog
        isOpen
        onClose={() => {}}
        event={null}
        defaultCalendarId="cal-ex"
        defaultTitle="Planning"
        prefillFrom={{ ...MEETING, id: 'ev-earlier' }}
        targetPinned
      />
    </StrictMode>,
  );
  return screen.findByRole('radio', { name: /selbst verschicken|send the invitation myself/i });
}

const byProvider = () =>
  screen.getByRole('radio', { name: /einladung durch exchange|invitation by exchange/i });
const anyWay = () => screen.queryAllByRole('radio', { name: /einladung|invitation/i });
const notifyBox = () =>
  screen.queryByRole('checkbox', { name: /teilnehmer benachrichtigen|notify attendees/i });
const settledNote = () => screen.queryByText(/selbst als datei|yourself, as a file/i);

describe('EventDialog → who sends the invitations', () => {
  it('offers both ways for a new meeting, the provider’s first', async () => {
    const byFile = await openNew();
    expect((byProvider() as HTMLInputElement).checked).toBe(true);
    expect((byFile as HTMLInputElement).checked).toBe(false);
    // The provider's way keeps the switch it always had.
    expect(notifyBox()).not.toBeNull();
  });

  it('saves the file way silently and remembers it for the calendar', async () => {
    const byFile = await openNew();
    fireEvent.click(byFile);
    // The provider tells nobody, so there is nothing to switch on.
    await waitFor(() => expect(notifyBox()).toBeNull());
    fireEvent.click(screen.getByRole('button', { name: /^anlegen$|^create$/i }));
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((call) => call[0] === 'create_event')).toBe(true),
    );
    const create = invokeMock.mock.calls.filter((call) => call[0] === 'create_event').pop();
    const sent = (create?.[1] as { request: CalendarEvent }).request;
    expect(sent.invites_by_file).toBe(true);
    expect(sent.send_invitations).toBe(false);
    expect(sent.attendees).toEqual(['ana@example.org']);
    await waitFor(() => expect(prefs['calendar.cal-ex.invitationWay']).toBe('file'));
    // Then: "Send the invitation now?" (E11), for the meeting as saved.
    await waitFor(() => expect(openSendInvitation).toHaveBeenCalledTimes(1));
    const [{ event: offered, offer }] = openSendInvitation.mock.calls[0] as [
      { event: CalendarEvent; offer: string },
    ];
    expect(offer).toBe('invite');
    expect(offered.id).toBe('S:NEW|CK');
  });

  it('offers nothing to send after a save the provider invites for', async () => {
    await openNew();
    fireEvent.click(screen.getByRole('button', { name: /^anlegen$|^create$/i }));
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((call) => call[0] === 'create_event')).toBe(true),
    );
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(openSendInvitation).not.toHaveBeenCalled();
  });

  it('opens a new meeting with the way last chosen in its calendar (E6)', async () => {
    prefs['calendar.cal-ex.invitationWay'] = 'file';
    const byFile = await openNew();
    await waitFor(() => expect((byFile as HTMLInputElement).checked).toBe(true));
  });

  it('asks to save first rather than drop a change on screen', async () => {
    // Review round 1, finding 14: the send dialog takes the editor's place.
    await openSaved({ ...MEETING, invites_by_file: true });
    fireEvent.change(screen.getByLabelText(/^titel$|^title$/i), {
      target: { value: 'Planning, moved' },
    });
    fireEvent.click(
      screen.getByRole('button', { name: /einladung verschicken|send invitation/i }),
    );
    expect(openSendInvitation).not.toHaveBeenCalled();
    expect(said.join(' ')).toMatch(/speichere zuerst|save first/i);
  });

  it('keeps a saved meeting’s way: no choice, and the provider’s switch', async () => {
    await openSaved(MEETING);
    expect(anyWay()).toHaveLength(0);
    expect(settledNote()).toBeNull();
    expect(notifyBox()).not.toBeNull();
  });

  it('says so where a saved meeting is invited by file, and offers to send it', async () => {
    await openSaved({ ...MEETING, invites_by_file: true });
    expect(anyWay()).toHaveLength(0);
    expect(settledNote()).not.toBeNull();
    expect(notifyBox()).toBeNull();
    fireEvent.click(
      screen.getByRole('button', { name: /einladung verschicken|send invitation/i }),
    );
    expect(openSendInvitation).toHaveBeenCalledWith(
      expect.objectContaining({ offer: 'menu' }),
    );
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(true),
    );
    const update = invokeMock.mock.calls.filter((call) => call[0] === 'update_event').pop();
    const sent = (update?.[1] as { event: CalendarEvent }).event;
    expect(sent.invites_by_file).toBe(true);
    expect(sent.send_invitations).toBe(false);
  });
});
