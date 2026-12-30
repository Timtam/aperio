import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { Calendar } from '../../api/types';
import { brought, droppedBy } from '@aperio/shared/testing/bringing';
import { anEvent } from '@aperio/shared/testing/items';
import { asks, removed } from '@aperio/shared/testing/removals';
import { storedSettings } from '../../testing/settings';

/** An event deleted in a view, or dropped in it: the view says what became of it. */

const h = vi.hoisted(() => ({
  viewState: {
    anchor: new Date(2026, 11, 24),
    pageTurn: 0,
    setAnchor: () => {},
    goPrev: () => {},
    goNext: () => {},
    jumpToToday: () => {},
  },
  store: {
    calendars: [] as unknown[],
    colorLabels: [],
    taskLists: [],
    selectedCalendarIds: new Set<string>(),
  },
  events: { events: [] as unknown[], calendarById: new Map(), loading: false },
  dialogs: {
    openEventDialog: () => {},
    openTaskDialog: () => {},
    openCreateChooser: () => {},
    openMoveCopy: () => {},
    invalidateData: vi.fn(),
    dataVersion: 0,
  },
  /** What the core answers to a deletion, one after the other. */
  steps: [] as unknown[],
  /** And to a drop. */
  dropped: null as unknown,
  announce: vi.fn(),
  invoke: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../state/viewStateContext', () => ({ useViewState: () => h.viewState }));
vi.mock('../../state/useCalendarView', async () => {
  const { showing } = await import('@aperio/shared/testing/calendarWindow');
  const lists = { taskListById: new Map() };
  return { useCalendarView: () => showing({ ...h.events, ...lists }) };
});
vi.mock('../../state/useTaskStatusToggle', () => ({ useTaskStatusToggle: () => () => {} }));
vi.mock('../../state/calendarStoreContext', () => ({ useCalendarStore: () => h.store }));
vi.mock('../../state/useChipContextMenu', () => ({ useChipContextMenu: () => ({}) }));
vi.mock('../../state/dialogStateContext', () => ({ useDialogState: () => h.dialogs }));
vi.mock('../../state/useDayLogSummaries', () => ({
  useDayLogSummaries: () => ({ symbolsFor: () => '', spokenFor: () => '' }),
}));
vi.mock('../../state/useDayMarkers', () => ({ useDayMarkers: () => ({ markers: [] }) }));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('../DayCheckInButton', () => ({ DayCheckInButton: () => null }));
vi.mock('../BacklogRail', () => ({ BacklogRail: () => null }));
vi.mock('../GroupSuggestionNotice', () => ({ GroupSuggestionNotice: () => null }));

const CALENDAR = { id: 'cal-1', name: 'Privat', read_only: false } as Calendar;
const EVENT = anEvent();
const VIEWS = {
  day: async () => (await import('./DayView')).DayView,
  week: async () => (await import('./WeekView')).WeekView,
  month: async () => (await import('./MonthView')).MonthView,
  agenda: async () => (await import('./AgendaView')).AgendaView,
};

beforeEach(() => storedSettings({ dayViewMode: 'list', dayStartMin: 0, dayEndMin: 1440 }));

beforeEach(() => {
  document.body.innerHTML = '';
  Element.prototype.scrollIntoView = () => {};
  h.store.calendars = [CALENDAR];
  h.events.events = [EVENT];
  h.events.calendarById = new Map([[CALENDAR.id, CALENDAR]]);
  h.announce.mockReset();
  h.dialogs.invalidateData.mockReset();
  h.invoke.mockReset().mockImplementation((command: string) => {
    if (command === 'remove_event') return Promise.resolve(h.steps.shift());
    if (command === 'drop_event') return Promise.resolve(h.dropped);
    return Promise.resolve(null);
  });
});

async function show(view: keyof typeof VIEWS) {
  const View = await VIEWS[view]();
  const { container } = render(<View />);
  await act(async () => {});
  return container;
}

describe('deleting an event', () => {
  it.each(['day', 'week', 'month', 'agenda'] as const)(
    'asks and says what became of it in the %s view',
    async (view) => {
      h.steps = [asks('sure', 'Löschen?', { yes: '!Ja' }), removed('Geht später.')];
      await show(view);
      const grid = screen.queryByRole('grid');
      const list = grid ?? screen.getAllByRole('listbox')[0];
      act(() => list.focus());
      // In a grid Tab steps onto the day's first entry.
      if (grid) fireEvent.keyDown(grid, { key: 'Tab' });
      fireEvent.keyDown(list, { key: 'Delete' });
      fireEvent.click(await screen.findByRole('button', { name: 'Ja' }));
      await waitFor(() => expect(h.dialogs.invalidateData).toHaveBeenCalledTimes(1));
      expect(h.announce.mock.calls).toEqual([['Geht später.']]);
    },
  );
});

describe('an event dropped in the day view', () => {
  it('goes to the time it was let go at, and what became of it is said', async () => {
    await storedSettings({ dayViewMode: 'grid', dayStartMin: 0, dayEndMin: 1440 });
    h.dropped = brought('Verschoben. Wartet.');
    const container = await show('day');
    const dataTransfer = {
      getData: (type: string) =>
        type === 'application/aperio-event' ? JSON.stringify(EVENT) : '',
      types: ['application/aperio-event'],
    };
    await act(async () => {
      fireEvent.drop(container.querySelector('.day-list')!, { dataTransfer });
    });
    await waitFor(() => expect(h.dialogs.invalidateData).toHaveBeenCalledTimes(1));
    // Without a layout every point of the grid is its first minute.
    expect(droppedBy(h.invoke.mock.calls)).toMatchObject([
      { event_id: EVENT.id, to: { day: '2026-12-24', minute: 0 } },
    ]);
    expect(h.announce.mock.calls).toEqual([['Verschoben. Wartet.']]);
  });
});
