import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';

/**
 * Who sends a meeting's invitations (DESIGN-invitation-file.md, E1, E5, E6):
 * two options under the guests while a meeting gets its first ones, where the
 * calendar offers both. Sending them oneself saves the meeting with
 * `invites_by_file`, asks the provider to tell nobody, hides "Notify
 * attendees", and is remembered for the calendar's next meeting. Once saved
 * with guests, the way stays, and a sentence says which it is.
 */

const { invokeMock, prefs, said, slot } = vi.hoisted(() => {
  const prefs: Record<string, string> = {};
  const said: string[] = [];
  /** What becomes of the slot a detached occurrence leaves; `null`: it is gone. */
  const slot = { left: null as string | null };
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'update_event') {
      return Promise.resolve((payload as { event: unknown }).event);
    }
    if (command === 'create_event') {
      const { request } = payload as { request: Record<string, unknown> };
      return Promise.resolve({ ...request, id: 'S:NEW|CK' });
    }
    if (command === 'detach_occurrence') {
      const { detach } = payload as { detach: { calendar_id: string; event: object } };
      const original_left_in = slot.left
        ? { container: detach.calendar_id, deletion: slot.left }
        : null;
      return Promise.resolve({ ...detach.event, id: 'S:NEW|CK', original_left_in });
    }
    if (command === 'calendar_current_user_email') {
      return Promise.resolve('me@example.com');
    }
    // The title field looks for earlier appointments as one types.
    if (command === 'search') {
      return Promise.resolve({ events: [], tasks: [] });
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
  return { invokeMock, prefs, said, slot };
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

const ICLOUD = {
  id: 'cal-icloud',
  name: 'Privat',
  read_only: false,
  account_id: 'acc-icloud',
  supports_scheduling: true,
  always_notifies_attendees: true,
  invitations_reply_only: true,
  invites_by_file: true,
  notifier_name: 'iCloud',
} as unknown as Calendar;

const STORE = {
  calendars: [EXCHANGE, ICLOUD] as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-ex', 'cal-icloud']),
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
const byFileRadio = () =>
  screen.getByRole('radio', { name: /selbst verschicken|send the invitation myself/i });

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
    // Time for a send dialog to come, and the save's last updates, inside act.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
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

  it('asks to save first, offering the file, where only a zone was picked (E14)', async () => {
    await openSaved({ ...MEETING, invites_by_file: true });
    const zone = screen.getByRole('button', { name: /^zeitzone beginn: /i });
    zone.focus();
    fireEvent.click(zone);
    const picker = await screen.findByRole('dialog', { name: /^zeitzone beginn$/i });
    // A row of the list as it opens: the announcer here is a new function
    // each render, which starts a typed search over.
    const tokyo = within(picker)
      .getAllByRole('option')
      .find((option) => option.textContent?.includes('Tokyo'));
    await act(async () => {
      fireEvent.mouseDown(tokyo!);
    });
    said.length = 0;
    fireEvent.click(
      screen.getByRole('button', { name: /einladung verschicken|send invitation/i }),
    );
    expect(openSendInvitation).not.toHaveBeenCalled();
    // The file names the zone: the save offers it (`saveFirst`), not only
    // asks to save (`saveFirstOnly`).
    expect(said).toEqual([
      'Speichere zuerst. Danach bietet Aperio an, die Einladung mit dem neuen Stand zu verschicken.',
    ]);
  });

  it('asks only to save first when the change is not in the file', async () => {
    // Review round 5, finding 3: a save that tells the guests nothing offers
    // nothing, so the sentence promises no offer.
    await openSaved({ ...MEETING, invites_by_file: true });
    const picker = screen.getByRole('combobox', { name: /^kalender$|^calendar$/i });
    // The calendar's own reads (signatures, defaults) land inside act.
    await act(async () => {
      fireEvent.change(picker, { target: { value: 'cal-icloud' } });
    });
    fireEvent.click(
      screen.getByRole('button', { name: /einladung verschicken|send invitation/i }),
    );
    expect(openSendInvitation).not.toHaveBeenCalled();
    expect(said.join(' ')).toMatch(
      /danach verschickst du die einladung mit|then send the invitation with/i,
    );
  });

  it('asks to save first when the way was switched on screen', async () => {
    // Review round 3, finding 14: the file is the meeting as saved.
    await openSaved({ ...MEETING, invites_by_file: true });
    fireEvent.click(screen.getByRole('radio', { name: /einladung durch exchange|invitation by exchange/i }));
    fireEvent.click(
      screen.getByRole('button', { name: /einladung verschicken|send invitation/i }),
    );
    expect(openSendInvitation).not.toHaveBeenCalled();
    expect(said.join(' ')).toMatch(/speichere zuerst|save first/i);
  });

  it('opens a saved meeting with its own way, which can be switched', async () => {
    // Toni, 2026-11-28: "überall umstellbar".
    await openSaved(MEETING);
    expect(anyWay()).toHaveLength(2);
    expect((byProvider() as HTMLInputElement).checked).toBe(true);
    expect(notifyBox()).not.toBeNull();
    // Exchange keeps quiet when it switches: no question.
    fireEvent.click(byFileRadio());
    await waitFor(() => expect((byFileRadio() as HTMLInputElement).checked).toBe(true));
    expect(screen.queryByRole('dialog', { name: /selbst verschicken\?|yourself\?/i })).toBeNull();
    expect(notifyBox()).toBeNull();
  });

  it('asks before iCloud would cancel the meeting for its guests', async () => {
    // Rounds 3 and 4 of icloud-invite: a question, not a sentence.
    await openSaved({ ...MEETING, calendar_id: 'cal-icloud' });
    fireEvent.click(byFileRadio());
    const message = await screen.findByText(/icloud schickt den gästen|icloud sends the guests/i);
    expect(message).toBeTruthy();
    expect((byFileRadio() as HTMLInputElement).checked).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: /^nein$|^no$/i }));
    await waitFor(() =>
      expect(screen.queryByText(/icloud schickt den gästen|icloud sends the guests/i)).toBeNull(),
    );
    expect((byFileRadio() as HTMLInputElement).checked).toBe(false);
    fireEvent.click(byFileRadio());
    fireEvent.click(await screen.findByRole('button', { name: /ja, umstellen|yes, switch/i }));
    await waitFor(() => expect((byFileRadio() as HTMLInputElement).checked).toBe(true));
  });

  it('asks where the meeting is stored, whichever calendar the form shows', async () => {
    // Review round 3, finding 13: iCloud cancels where the original is
    // rewritten or deleted, a move to another calendar included.
    await openSaved({ ...MEETING, calendar_id: 'cal-icloud' });
    const picker = screen.getByRole('combobox', { name: /^kalender$|^calendar$/i });
    fireEvent.change(picker, { target: { value: 'cal-ex' } });
    fireEvent.click(byFileRadio());
    expect(
      await screen.findByText(/icloud schickt den gästen|icloud sends the guests/i),
    ).toBeTruthy();
    expect((byFileRadio() as HTMLInputElement).checked).toBe(false);
  });

  it('asks nothing for a meeting stored where no cancellation comes, and keeps the pick', async () => {
    // Review round 3, finding 13: an Exchange meeting moved into iCloud is
    // created there anew, and Exchange deletes its original silently.
    await openSaved(MEETING);
    fireEvent.click(byFileRadio());
    await waitFor(() => expect((byFileRadio() as HTMLInputElement).checked).toBe(true));
    const picker = screen.getByRole('combobox', { name: /^kalender$|^calendar$/i });
    fireEvent.change(picker, { target: { value: 'cal-icloud' } });
    await waitFor(() => expect((byFileRadio() as HTMLInputElement).checked).toBe(true));
    expect(screen.queryByText(/icloud schickt den gästen|icloud sends the guests/i)).toBeNull();
  });

  it('remembers no way when a saved meeting keeps its own (E6)', async () => {
    // Review round 2, finding 11.
    await openSaved(MEETING);
    fireEvent.change(screen.getByLabelText(/^titel$|^title$/i), {
      target: { value: 'Planning, renamed' },
    });
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(true),
    );
    expect(prefs['calendar.cal-ex.invitationWay']).toBeUndefined();
  });

  it('offers a cancellation to a removed guest, then the update to the others', async () => {
    // Stage 7.
    await openSaved({
      ...MEETING,
      attendees: ['ana@example.org', 'Bo <bo@example.org>'],
      invites_by_file: true,
    });
    fireEvent.click(screen.getByRole('button', { name: 'Bo <bo@example.org> entfernen' }));
    fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));
    await waitFor(() => expect(openSendInvitation).toHaveBeenCalledTimes(1));
    const [send] = openSendInvitation.mock.calls[0] as [
      { event: CalendarEvent; offer: string; to: string[]; then: { offer: string } | null },
    ];
    expect(send.offer).toBe('cancel');
    expect(send.to).toEqual(['Bo <bo@example.org>']);
    expect(send.event.attendees).toEqual(['ana@example.org']);
    expect(send.then?.offer).toBe('update');
  });

  it('opens a meeting invited by file with that way, and offers to send it', async () => {
    await openSaved({ ...MEETING, invites_by_file: true });
    expect((byFileRadio() as HTMLInputElement).checked).toBe(true);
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

describe('EventDialog → one occurrence of a meeting invited by file (E14)', () => {
  /** A calendar that keeps a changed occurrence, and its own zone. */
  const CALDAV = {
    id: 'cal-dav',
    name: 'Arbeit',
    read_only: false,
    account_id: 'acc-dav',
    supports_scheduling: true,
    always_notifies_attendees: false,
    invitations_reply_only: false,
    invites_by_file: true,
    notifier_name: 'CalDAV',
    occurrence_zone: true,
    stores_occurrence_exceptions: true,
  } as unknown as Calendar;
  /** Monday 14 December 2026, 10:00 in Berlin: one occurrence of a weekly
   *  meeting, as the view expands it. */
  const OCCURRENCE = {
    ...MEETING,
    id: 'S:SERIES@2026-12-14T09:00:00.000Z',
    series_id: 'S:SERIES',
    occurrence_start: '2026-12-14T09:00:00.000Z',
    calendar_id: 'cal-dav',
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
    tzid: 'Europe/Berlin',
    end_tzid: 'Europe/Berlin',
    invites_by_file: true,
  } as unknown as CalendarEvent;

  async function openOccurrence(calendar = CALDAV) {
    STORE.calendars.push(calendar);
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={OCCURRENCE} initialScope="occurrence" />
      </StrictMode>,
    );
    await screen.findByText('ana@example.org');
  }

  afterEach(() => {
    STORE.calendars = STORE.calendars.filter((calendar) => calendar.id !== 'cal-dav');
    slot.left = null;
  });

  // One that leaves its series is a new appointment to invite to. Its series has a gap
  // to tell of once the slot is gone.
  it.each([
    [null, true],
    ['waits', false],
    ['refused', false],
  ])('offers what is to send where the slot it left is %s', async (left, gap) => {
    slot.left = left;
    await openOccurrence({ ...CALDAV, stores_occurrence_exceptions: false } as Calendar);
    fireEvent.click(screen.getByRole('button', { name: /^speichern$/i }));
    if (left) {
      await screen.findByText(/als eigener Termin gespeichert/);
      expect(openSendInvitation).not.toHaveBeenCalled();
      fireEvent.click(screen.getByRole('button', { name: /^schließen$/i }));
    }
    await waitFor(() => expect(openSendInvitation).toHaveBeenCalledTimes(1));
    const invites = { event: expect.objectContaining({ id: 'S:NEW|CK' }), offer: 'invite' };
    expect(openSendInvitation).toHaveBeenCalledWith(
      gap ? { event: OCCURRENCE, offer: 'update', then: invites } : invites,
    );
  });

  it('offers the update where only its zone changed', async () => {
    await openOccurrence();
    const zone = screen.getByRole('button', { name: /^zeitzone beginn: /i });
    zone.focus();
    fireEvent.click(zone);
    const picker = await screen.findByRole('dialog', { name: /^zeitzone beginn$/i });
    const tokyo = within(picker)
      .getAllByRole('option')
      .find((option) => option.textContent?.includes('Tokyo'));
    await act(async () => {
      fireEvent.mouseDown(tokyo!);
    });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$/i }));
    await waitFor(() => expect(openSendInvitation).toHaveBeenCalledTimes(1));
    const update = invokeMock.mock.calls.filter((call) => call[0] === 'update_event').pop();
    const sent = (update?.[1] as { event: CalendarEvent }).event;
    // The instants stay; the zone is the change the guests hear of.
    expect(sent.start).toBe(OCCURRENCE.start);
    expect(sent.tzid).toBe('Asia/Tokyo');
    expect(openSendInvitation).toHaveBeenCalledWith({ event: OCCURRENCE, offer: 'update' });
  });

  it('offers nothing where nothing changed', async () => {
    await openOccurrence();
    fireEvent.click(screen.getByRole('button', { name: /^speichern$/i }));
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(true),
    );
    await act(async () => {});
    expect(openSendInvitation).not.toHaveBeenCalled();
  });
});
