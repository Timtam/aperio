import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { DeleteEventScopeDialog } from './DeleteEventScopeDialog';

/**
 * Deleting one occurrence of a series (decisions 80a, 83b).
 *
 * On someone else's meeting the dialog says that the organizer gets a
 * decline, and it does not offer to end their series early — the provider
 * refuses that, and a button that can only fail is not a choice.
 */

const CALENDARS: Calendar[] = [
  {
    id: 'cal-icloud',
    name: 'iCloud',
    read_only: false,
    supports_scheduling: true,
    always_notifies_attendees: true,
    invitations_reply_only: true,
    notifier_name: 'iCloud',
  } as unknown as Calendar,
  {
    id: 'cal-exchange',
    name: 'Exchange',
    read_only: false,
    supports_scheduling: true,
  } as unknown as Calendar,
];
const STORE = { calendars: CALENDARS };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
const { meetingToo } = vi.hoisted(() => ({
  meetingToo: vi.fn((_event: unknown, _reach: unknown): Promise<unknown> => Promise.resolve(null)),
}));
vi.mock('../state/meetingToo', () => ({ meetingToo }));

const WEBEX = { service: 'Webex', preselected: false, tellsGuests: false, more: 0 };

const occurrence = (calendarId: string, organizedElsewhere: boolean) =>
  ({
    id: 'ev-1@2026-11-16T15:00:00.000Z',
    series_id: 'ev-1',
    calendar_id: calendarId,
    title: 'Planung',
    attendees: ['bob@example.net'],
    organizer: organizedElsewhere ? 'boss@example.net' : 'me@example.com',
    organized_elsewhere: organizedElsewhere,
  }) as unknown as CalendarEvent;

afterEach(() => {
  document.body.innerHTML = '';
  meetingToo.mockReset().mockResolvedValue(null);
});

async function open(event: CalendarEvent, tellGuests?: boolean) {
  const on = { onOccurrence: vi.fn(), onThisAndFuture: vi.fn(), onSeries: vi.fn() };
  render(
    <DeleteEventScopeDialog
      isOpen
      onClose={() => {}}
      title={event.title}
      event={event}
      tellGuests={tellGuests}
      {...on}
    />,
  );
  await screen.findByRole('dialog');
  return on;
}

const thisAndFuture = () =>
  screen.queryByRole('button', {
    name: /diesen und alle folgenden|this and all following/i,
  });

describe('DeleteEventScopeDialog', () => {
  it('says the organizer gets a decline, and offers no truncation (77a, 83b)', async () => {
    await open(occurrence('cal-icloud', true));
    expect(
      screen.getByText(/Organisator bekommt eine Absage|organizer gets a decline/i),
    ).toBeInTheDocument();
    expect(thisAndFuture()).toBeNull();
  });

  it('keeps the full choice for a meeting the account organizes', async () => {
    await open(occurrence('cal-exchange', false));
    expect(
      screen.queryByText(/Organisator bekommt eine Absage|organizer gets a decline/i),
    ).toBeNull();
    expect(thisAndFuture()).not.toBeNull();
  });

  it('asks whether the meeting goes with the whole series, preset where Aperio made it (S5)', async () => {
    meetingToo.mockResolvedValue({ ...WEBEX, preselected: true, goesWith: 'series' });
    const on = await open({ ...occurrence('cal-exchange', false), attendees: [] } as CalendarEvent);
    const too = screen.getByRole('checkbox', {
      name: 'Webex-Meeting auch löschen, wenn die ganze Serie gelöscht wird',
    });
    expect(too).toBeChecked();
    await waitFor(() => expect(too).toHaveFocus());
    const press = (name: RegExp) => fireEvent.click(screen.getByRole('button', { name }));
    press(/ganze serie/i);
    expect(on.onSeries).toHaveBeenLastCalledWith(false, true);
    fireEvent.click(too);
    press(/ganze serie/i);
    expect(on.onSeries).toHaveBeenLastCalledWith(false, false);
    press(/diesen und alle folgenden/i);
    expect(on.onThisAndFuture).toHaveBeenLastCalledWith(false, false);
    press(/nur diese/i);
    expect(on.onOccurrence).toHaveBeenLastCalledWith(false, false);
  });

  it("asks of one date's own meeting too, and takes it along with that date", async () => {
    meetingToo.mockResolvedValue({
      ...WEBEX,
      preselected: true,
      more: 2,
      goesWith: 'date_or_series',
    });
    const row = { ...occurrence('cal-exchange', false), attendees: [] } as CalendarEvent;
    const on = await open(row);
    expect(meetingToo).toHaveBeenLastCalledWith(row, 'asked');
    expect(
      screen.getByRole('checkbox', {
        name: 'Webex-Meeting auch löschen, wenn nur dieser Termin oder die ganze Serie gelöscht wird',
      }),
    ).toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: /nur diese/i }));
    expect(on.onOccurrence).toHaveBeenLastCalledWith(false, true);
  });

  it('asks whether to notify first, and then about the meeting', async () => {
    meetingToo.mockResolvedValue({ ...WEBEX, goesWith: 'series' });
    await open(occurrence('cal-exchange', false));
    await waitFor(() => expect(screen.getAllByRole('radio')[0]).toHaveFocus());
    expect(screen.getByRole('checkbox')).not.toBeChecked();
  });

  it('starts from what the menu entry said of the attendees', async () => {
    const on = await open(occurrence('cal-exchange', false), false);
    const silent = screen.getAllByRole('radio')[1];
    expect(silent).toBeChecked();
    await waitFor(() => expect(silent).toHaveFocus());
    fireEvent.click(screen.getByRole('button', { name: /ganze serie/i }));
    expect(on.onSeries).toHaveBeenLastCalledWith(false, false);
  });
});
