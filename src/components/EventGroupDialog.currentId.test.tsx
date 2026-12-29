import { afterEach, describe, expect, it, vi } from 'vitest';
import { useEffect, useState } from 'react';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import { followSavedEventId, onSavedEventIdChange } from '@aperio/shared';

import type { CalendarEvent } from '../api/types';

/**
 * A provider re-mints an event's id behind the group dialog's back (Exchange's
 * ChangeKey: an answer to an invitation, a deleted occurrence, an edit in
 * Outlook or on another device), and the host's healing moves the member onto
 * the new id. The dialog asks under the id the event has now; before, it asked
 * under the one it was opened with and said the event was in no group
 * (TODO A9, 2026-11-28).
 */
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => ({
    calendars: [{ id: 'cal-ews', name: 'Exchange', read_only: false }],
    selectedCalendarIds: new Set(['cal-ews']),
  }),
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ openEventDialog: () => {}, dataVersion: 0 }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));

import { EventGroupDialog } from './EventGroupDialog';

const opened = {
  id: 'M:A|ck1',
  calendar_id: 'cal-ews',
  title: 'Teamrunde',
  description: null,
  location: null,
  start: '2026-12-04T09:00:00.000Z',
  end: '2026-12-04T10:00:00.000Z',
  all_day: false,
  recurrence: null,
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

const group = {
  id: 'g1',
  created_at: '2026-11-01T00:00:00Z',
  updated_at: '2026-11-01T00:00:00Z',
  members: [
    { calendar_id: 'cal-ews', event_id: 'M:A|ck2', title: 'Teamrunde', starts_at: opened.start, added_at: '2026-11-01T00:00:00Z' },
    { calendar_id: 'cal-private', event_id: 'ev-copy', title: 'Teamrunde', starts_at: opened.start, added_at: '2026-11-01T00:00:01Z' },
  ],
};

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockReset();
});

describe('EventGroupDialog → the event under the id it has now', () => {
  it('finds the group the member followed to a new id', async () => {
    invokeMock.mockImplementation((command: string, payload?: unknown) => {
      if (command === 'get_event_by_id') return Promise.resolve({ ...opened, id: 'M:A|ck2' });
      if (command === 'event_groups_for_events') {
        const asked = (payload as { events: { event_id: string }[] }).events[0].event_id;
        return Promise.resolve(asked === 'M:A|ck2' ? [group] : []);
      }
      return Promise.resolve([]);
    });
    render(<EventGroupDialog isOpen onClose={() => {}} event={opened} />);
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.some(
          ([command, payload]) =>
            command === 'event_groups_for_events' &&
            (payload as { events: { event_id: string }[] }).events[0].event_id === 'M:A|ck2',
        ),
      ).toBe(true),
    );
    // The member list holds the other copy, and the status names the group.
    expect(
      await screen.findByText(/meint dieselbe Verabredung wie 1 weiterer Termin/),
    ).toBeTruthy();
    expect(screen.queryByText(/mit keinem anderen Termin gruppiert/)).toBeNull();
  });

  it('still finds the group while the member waits on the old id for the healing', async () => {
    const onOld = {
      ...group,
      members: [{ ...group.members[0], event_id: 'M:A|ck1' }, group.members[1]],
    };
    invokeMock.mockImplementation((command: string, payload?: unknown) => {
      if (command === 'get_event_by_id') return Promise.resolve({ ...opened, id: 'M:A|ck2' });
      if (command === 'event_groups_for_events') {
        const asked = (payload as { events: { event_id: string }[] }).events.map((e) => e.event_id);
        return Promise.resolve(asked.includes('M:A|ck1') ? [onOld] : []);
      }
      return Promise.resolve([]);
    });
    render(<EventGroupDialog isOpen onClose={() => {}} event={opened} />);
    expect(
      await screen.findByText(/meint dieselbe Verabredung wie 1 weiterer Termin/),
    ).toBeTruthy();
  });

  it('keeps the group found under the old id once the frame follows the new one', async () => {
    // The dialog in its frame, following a reported new id as DialogState
    // does: the reload under the new id must not drop the group the member
    // still holds under the old one (review of the A9 gaps, 2026-11-28).
    function Framed() {
      const [shown, setShown] = useState(opened);
      useEffect(
        () => onSavedEventIdChange((change) => setShown((e) => followSavedEventId(e, change))),
        [],
      );
      return <EventGroupDialog isOpen onClose={() => {}} event={shown} />;
    }
    const onOld = {
      ...group,
      members: [{ ...group.members[0], event_id: 'M:A|ck1' }, group.members[1]],
    };
    invokeMock.mockImplementation((command: string, payload?: unknown) => {
      if (command === 'get_event_by_id') return Promise.resolve({ ...opened, id: 'M:A|ck2' });
      if (command === 'event_groups_for_events') {
        const asked = (payload as { events: { event_id: string }[] }).events.map((e) => e.event_id);
        return Promise.resolve(asked.includes('M:A|ck1') ? [onOld] : []);
      }
      // Lists for the day read; `ungroup_event` answers what is left: none.
      if (command === 'ungroup_event') return Promise.resolve(null);
      return Promise.resolve([]);
    });
    render(<Framed />);
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.filter(([command]) => command === 'event_groups_for_events').length,
      ).toBeGreaterThanOrEqual(2),
    );
    expect(
      await screen.findByText(/meint dieselbe Verabredung wie 1 weiterer Termin/),
    ).toBeTruthy();
    // Taken out under the id the group holds it by.
    fireEvent.click(screen.getByRole('button', { name: 'Diesen Termin herauslösen' }));
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.some(
          ([command, payload]) =>
            command === 'ungroup_event' &&
            (payload as { event_id: string }).event_id === 'M:A|ck1',
        ),
      ).toBe(true),
    );
  });

  it('takes the event out under the id its group holds it by at that moment', async () => {
    // The group is found under the old id; then a day read heals the member
    // onto the new one. A snapshot of the old id took out nothing and said it
    // had (review of the A9 gaps, round 3).
    function Framed() {
      const [shown, setShown] = useState(opened);
      useEffect(
        () => onSavedEventIdChange((change) => setShown((e) => followSavedEventId(e, change))),
        [],
      );
      return <EventGroupDialog isOpen onClose={() => {}} event={shown} />;
    }
    let memberOn = 'M:A|ck1';
    invokeMock.mockImplementation((command: string, payload?: unknown) => {
      if (command === 'get_event_by_id') return Promise.resolve({ ...opened, id: 'M:A|ck2' });
      if (command === 'event_groups_for_events') {
        const asked = (payload as { events: { event_id: string }[] }).events.map((e) => e.event_id);
        return Promise.resolve(
          asked.includes(memberOn)
            ? [{ ...group, members: [{ ...group.members[0], event_id: memberOn }, group.members[1]] }]
            : [],
        );
      }
      // Lists for the day read; `ungroup_event` answers what is left: none.
      if (command === 'ungroup_event') return Promise.resolve(null);
      return Promise.resolve([]);
    });
    render(<Framed />);
    expect(
      await screen.findByText(/meint dieselbe Verabredung wie 1 weiterer Termin/),
    ).toBeTruthy();
    memberOn = 'M:A|ck2';
    fireEvent.click(screen.getByRole('button', { name: 'Diesen Termin herauslösen' }));
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.some(
          ([command, payload]) =>
            command === 'ungroup_event' &&
            (payload as { event_id: string }).event_id === 'M:A|ck2',
        ),
      ).toBe(true),
    );
  });

  it('keeps what the user is doing when the event follows a new id while open', async () => {
    invokeMock.mockImplementation((command: string, payload?: unknown) => {
      if (command === 'get_event_by_id') {
        return Promise.resolve({ ...opened, id: (payload as { id: string }).id });
      }
      if (command === 'event_groups_for_events') {
        // The member stands on whichever id is asked: the host's healing
        // has followed the event.
        const asked = (payload as { events: { event_id: string }[] }).events[0].event_id;
        return Promise.resolve([
          { ...group, members: [{ ...group.members[0], event_id: asked }, group.members[1]] },
        ]);
      }
      return Promise.resolve([]);
    });
    const { rerender } = render(<EventGroupDialog isOpen onClose={() => {}} event={opened} />);
    expect(
      await screen.findByText(/meint dieselbe Verabredung wie 1 weiterer Termin/),
    ).toBeTruthy();
    act(() => {
      rerender(
        <EventGroupDialog isOpen onClose={() => {}} event={{ ...opened, id: 'M:A|ck2' }} />,
      );
    });
    // No reset: the status does not fall back to loading, the members stay.
    expect(screen.queryByText(/^Lädt/)).toBeNull();
    expect(screen.getByText(/meint dieselbe Verabredung wie 1 weiterer Termin/)).toBeTruthy();
  });
});
