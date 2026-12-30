import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';

// Mock the Tauri invoke entrypoint. The api/client module re-exports
// thin wrappers, so this is the only place we have to intercept.
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

import { invoke } from '@tauri-apps/api/core';
import { CalendarStoreProvider } from './CalendarStore';
import { useCalendarStore } from './calendarStoreContext';
import { stored } from '@aperio/shared/testing/settingsHost';

const invokeMock = invoke as unknown as ReturnType<typeof vi.fn>;

function setupInvoke(handlers: Record<string, unknown[]>) {
  invokeMock.mockImplementation((cmd: string) => {
    if (cmd in handlers) {
      return Promise.resolve(handlers[cmd]);
    }
    return Promise.resolve([]);
  });
}

function Probe() {
  const store = useCalendarStore();
  return (
    <div>
      <span data-testid="cal-count">{store.calendars.length}</span>
      <span data-testid="cal-selected">
        {[...store.selectedCalendarIds].sort().join(',')}
      </span>
      <span data-testid="list-count">{store.taskLists.length}</span>
      <span data-testid="list-selected">
        {[...store.selectedTaskListIds].sort().join(',')}
      </span>
    </div>
  );
}

beforeEach(() => {
  invokeMock.mockReset();
});

describe('CalendarStoreProvider', () => {
  it('loads calendars and task lists on mount', async () => {
    setupInvoke({
      list_calendars: [
        { id: 'a', name: 'Work', color: null, read_only: false, default_sound: null },
        { id: 'b', name: 'Home', color: null, read_only: false, default_sound: null },
      ],
      list_task_lists: [
        {
          id: 'L1',
          name: 'Inbox',
          color: null,
          default_sound: null,
          embedded_in_calendar: null,
          read_only: false,
        },
      ],
    });

    render(
      <CalendarStoreProvider>
        <Probe />
      </CalendarStoreProvider>,
    );

    await waitFor(() => {
      expect(screen.getByTestId('cal-count').textContent).toBe('2');
      expect(screen.getByTestId('list-count').textContent).toBe('1');
    });
  });

  it('shows what this device does not hide, and nothing until that is known', async () => {
    stored.visibility.calendars = { b: false };
    setupInvoke({
      list_calendars: [
        { id: 'a', name: 'A', color: null, read_only: true, default_sound: null },
        { id: 'b', name: 'B', color: null, read_only: false, default_sound: null },
      ],
      list_contact_lists: [
        { id: 'friends', name: 'Friends', read_only: false },
        { id: 'everybody', name: 'Everybody', read_only: true },
      ],
    });
    const seen: { selected: string[]; loading: boolean }[] = [];
    function Look() {
      const { selectedCalendarIds, selectedContactListIds, calendarsLoading } =
        useCalendarStore();
      seen.push({
        selected: [...selectedCalendarIds, ...selectedContactListIds],
        loading: calendarsLoading,
      });
      return null;
    }
    render(
      <CalendarStoreProvider>
        <Look />
      </CalendarStoreProvider>,
    );
    await waitFor(() =>
      expect(seen.at(-1)).toEqual({ selected: ['a', 'friends'], loading: false }),
    );
    expect(seen.some(({ selected }) => selected.includes('b'))).toBe(false);
    expect(seen.some(({ selected, loading }) => !loading && selected.length === 0)).toBe(false);
  });
});
