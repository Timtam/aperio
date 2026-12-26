import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { DeleteEventConfirm } from './DeleteEventConfirm';

/**
 * The views' Delete key asks what the editor, the chip menu and the phone ask
 * (decisions 70a, 80a): nothing about attendees for a plain event, "notify or
 * not" where the provider can delete silently, and where it cannot, the
 * sentence that says who informs the attendees.
 */

const CALENDARS: Calendar[] = [
  { id: 'cal-plain', name: 'Privat', read_only: false } as unknown as Calendar,
  {
    id: 'cal-exchange',
    name: 'Exchange',
    read_only: false,
    supports_scheduling: true,
  } as unknown as Calendar,
  {
    id: 'cal-icloud',
    name: 'iCloud',
    read_only: false,
    supports_scheduling: true,
    always_notifies_attendees: true,
    notifier_name: 'iCloud',
  } as unknown as Calendar,
  {
    // The same server, with the invitation rule the editors read (77a): a
    // meeting someone else organizes takes only this account's own reply.
    id: 'cal-icloud-invite',
    name: 'iCloud',
    read_only: false,
    supports_scheduling: true,
    always_notifies_attendees: true,
    invitations_reply_only: true,
    notifier_name: 'iCloud',
  } as unknown as Calendar,
];
const STORE = { calendars: CALENDARS };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
const { meetingToo } = vi.hoisted(() => ({
  meetingToo: vi.fn((_event: unknown): Promise<unknown> => Promise.resolve(null)),
}));
vi.mock('../state/meetingToo', () => ({ meetingToo }));

const meeting = (calendarId: string, organizedElsewhere = false) =>
  ({
    id: 'ev-1',
    calendar_id: calendarId,
    title: 'Planung',
    start: '2026-06-15T07:00:00.000Z',
    end: '2026-06-15T08:00:00.000Z',
    all_day: false,
    recurrence: null,
    attendees: ['bob@example.com'],
    organizer: 'me@example.com',
    organized_elsewhere: organizedElsewhere,
  }) as unknown as CalendarEvent;

afterEach(() => {
  document.body.innerHTML = '';
  meetingToo.mockReset().mockResolvedValue(null);
});

async function open(event: CalendarEvent, tellGuests?: boolean) {
  const onDelete = vi.fn();
  render(
    <DeleteEventConfirm
      event={event}
      tellGuests={tellGuests}
      onClose={() => {}}
      onDelete={onDelete}
    />,
  );
  await screen.findByRole('dialog');
  return onDelete;
}

const cancelButton = /absagen & teilnehmer benachrichtigen|cancel & notify attendees/i;
const silentButton = /ohne benachrichtigung entfernen|remove without notifying/i;

describe('DeleteEventConfirm', () => {
  it('confirms a plain delete of an event without guests to tell', async () => {
    const onDelete = await open({ ...meeting('cal-plain'), attendees: [] } as CalendarEvent);
    expect(screen.getByText(/Planung/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: cancelButton })).toBeNull();
    expect(screen.queryByRole('button', { name: silentButton })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /^(löschen|delete|bestätigen|confirm)$/i }));
    expect(onDelete).toHaveBeenCalledWith(expect.objectContaining({ id: 'ev-1' }), false, false);
  });

  it("asks nothing about someone else's meeting (70a)", async () => {
    const onDelete = await open(meeting('cal-icloud', true));
    expect(screen.queryByText(/iCloud informiert|iCloud informs/i)).toBeNull();
    expect(screen.queryByRole('button', { name: cancelButton })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /^(löschen|delete|bestätigen|confirm)$/i }));
    expect(onDelete).toHaveBeenCalledWith(expect.anything(), false, false);
  });

  it('offers to notify or not where the provider can delete silently', async () => {
    const onDelete = await open(meeting('cal-exchange'));
    fireEvent.click(screen.getByRole('button', { name: silentButton }));
    expect(onDelete).toHaveBeenLastCalledWith(expect.anything(), false, false);
    fireEvent.click(screen.getByRole('button', { name: cancelButton }));
    expect(onDelete).toHaveBeenLastCalledWith(expect.anything(), true, false);
  });

  it.each([
    [true, cancelButton, silentButton],
    [false, silentButton, cancelButton],
  ])('offers only what the menu entry said: told %s', async (tells, offered, other) => {
    const onDelete = await open(meeting('cal-exchange'), tells);
    expect(screen.queryByRole('button', { name: other })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: offered }));
    expect(onDelete).toHaveBeenLastCalledWith(expect.anything(), tells, false);
  });

  /**
   * Decision 98, from live round 6: an event whose own resource keeps the
   * server out of its scheduling (RFC 6638 `SCHEDULE-AGENT`) is cancelled for
   * nobody. The calendar still says "iCloud informs them" — the event says
   * otherwise, and the dialog says what is true.
   */
  it('says nobody is told where the event keeps the server out (98)', async () => {
    const onDelete = await open({
      ...meeting('cal-icloud'),
      scheduling_silenced: true,
    } as CalendarEvent);
    expect(
      screen.getByText(
        /Die Teilnehmer erfahren von der Absage nichts|attendees are not told about the cancellation/i,
      ),
    ).toBeInTheDocument();
    expect(screen.queryByText(/iCloud informiert|iCloud informs/i)).toBeNull();
    // Nothing is sent, so nothing is offered or claimed: a plain delete.
    expect(screen.queryByRole('button', { name: cancelButton })).toBeNull();
    expect(screen.queryByRole('button', { name: silentButton })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /^(löschen|delete|bestätigen|confirm)$/i }));
    expect(onDelete).toHaveBeenCalledWith(expect.anything(), false, false);
  });

  it('says the organizer gets a decline for an invitation (83b)', async () => {
    await open(meeting('cal-icloud-invite', true));
    expect(
      screen.getByText(/Der Organisator bekommt eine Absage|organizer gets a decline/i),
    ).toBeInTheDocument();
  });

  it('says the organizer hears nothing when the event keeps the server out (98)', async () => {
    await open({
      ...meeting('cal-icloud-invite', true),
      scheduling_silenced: true,
    } as CalendarEvent);
    expect(
      screen.getByText(/Der Organisator erfährt davon nichts|organizer is not told/i),
    ).toBeInTheDocument();
    expect(
      screen.queryByText(/Der Organisator bekommt eine Absage|organizer gets a decline/i),
    ).toBeNull();
  });

  it('says nothing about telling anyone on a calendar that never tells (98)', async () => {
    // The marker is about a SERVER that would otherwise send. On a calendar
    // that schedules nothing, nobody was ever going to be told, and saying so
    // would be noise — the shared rule answers `'none'` there, and the dialog
    // follows the rule rather than the raw flag.
    const onDelete = await open({
      ...meeting('cal-plain'),
      scheduling_silenced: true,
    } as CalendarEvent);
    expect(
      screen.queryByText(
        /Die Teilnehmer erfahren von der Absage nichts|attendees are not told about the cancellation/i,
      ),
    ).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /^(löschen|delete|bestätigen|confirm)$/i }));
    expect(onDelete).toHaveBeenCalledWith(expect.anything(), false, false);
  });

  it('says who informs the attendees where the provider always does, and cancels', async () => {
    const onDelete = await open(meeting('cal-icloud'));
    const sentence = /iCloud informiert die Teilnehmer über die Absage|iCloud informs the attendees of the cancellation/i;
    expect(screen.getByText(sentence)).toBeInTheDocument();
    // The message describes the buttons, so the sentence is heard on open.
    const describedBy = screen.getByRole('button', { name: cancelButton }).getAttribute('aria-describedby');
    expect(document.getElementById(describedBy!.split(' ')[0])?.textContent).toMatch(sentence);
    expect(screen.queryByRole('button', { name: silentButton })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: cancelButton }));
    expect(onDelete).toHaveBeenCalledWith(expect.anything(), true, false);
  });

  it('asks whether its meeting goes too, preset where Aperio made it (S5)', async () => {
    meetingToo.mockResolvedValue({ service: 'Webex', preselected: true, tellsGuests: true });
    const onDelete = await open({ ...meeting('cal-plain'), attendees: [] } as CalendarEvent);
    const too = screen.getByRole('checkbox', { name: 'Webex-Meeting auch löschen' });
    expect(too).toBeChecked();
    // Heard first, with the question it belongs to and what it brings.
    expect(too).toHaveFocus();
    expect(too).toHaveAccessibleDescription(
      /Planung.*Webex schickt den Teilnehmern dann selbst eine Absage\./,
    );
    const remove = () => fireEvent.click(screen.getByRole('button', { name: 'Löschen' }));
    remove();
    expect(onDelete).toHaveBeenLastCalledWith(expect.anything(), false, true);
    fireEvent.click(too);
    remove();
    expect(onDelete).toHaveBeenLastCalledWith(expect.anything(), false, false);
  });

  it('leaves a meeting that was only linked, unless you say so', async () => {
    meetingToo.mockResolvedValue({ service: 'Webex', preselected: false, tellsGuests: false });
    const onDelete = await open(meeting('cal-exchange'));
    const too = screen.getByRole('checkbox', { name: 'Webex-Meeting auch löschen' });
    expect(too).not.toBeChecked();
    fireEvent.click(too);
    fireEvent.click(screen.getByRole('button', { name: silentButton }));
    expect(onDelete).toHaveBeenLastCalledWith(expect.anything(), false, true);
  });

  it('opens with what it asks, not before', async () => {
    let answer = (_meeting: unknown) => {};
    meetingToo.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    render(<DeleteEventConfirm event={meeting('cal-plain')} onClose={() => {}} onDelete={vi.fn()} />);
    expect(screen.queryByRole('dialog')).toBeNull();
    answer(null);
    await screen.findByRole('dialog');
    expect(screen.queryByRole('checkbox')).toBeNull();
  });
});
