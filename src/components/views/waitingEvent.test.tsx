import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { Calendar, CalendarEvent } from '../../api/types';
import { anEvent } from '../../testing/pendingChanges';
import { asks, removed } from '../../testing/removals';
import { waitingHost } from '../../testing/waiting';

/** An event deleted in a view, or dragged while its provider cannot be reached: the view
 *  says what became of it. */

const h = vi.hoisted(() => ({
  viewState: {
    anchor: new Date(2026, 11, 24),
    pageTurn: 0,
    weekStartsOn: 1,
    weekNumbers: true,
    setAnchor: () => {},
    goPrev: () => {},
    goNext: () => {},
    jumpToToday: () => {},
  },
  store: {
    calendars: [] as unknown[],
    colorLabels: [],
    sectionColorById: new Map(),
    sectionsByList: {},
    loadSections: () => {},
    needSections: () => {},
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
  dayViewMode: 'list',
  /** What the core answers to a deletion, one after the other. */
  steps: [] as unknown[],
  announce: vi.fn(),
  invoke: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../state/viewStateContext', () => ({ useViewState: () => h.viewState }));
vi.mock('../../state/useEvents', () => ({ useEvents: () => h.events }));
vi.mock('../../state/useEventGroups', () => ({
  useEventGroups: (events: unknown[]) => ({ groups: [], events }),
}));
vi.mock('../../state/useTasks', () => {
  const tasks = { tasks: [], taskListById: new Map() };
  return { useTasks: () => tasks };
});
vi.mock('../../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({
    visualEffortSizing: false,
    priorityScale: 'three',
    dayViewMode: h.dayViewMode,
    dayStartMin: 0,
    dayEndMin: 1440,
  }),
}));
vi.mock('../../state/currentUser', () => ({ useCurrentUserByList: () => ({}) }));
vi.mock('../../state/useTaskListShowCompleted', () => ({
  useTaskListShowCompleted: () => ({ shouldShow: () => false }),
}));
vi.mock('../../state/useTaskStatusToggle', () => ({ useTaskStatusToggle: () => () => {} }));
vi.mock('../../state/calendarStoreContext', () => ({ useCalendarStore: () => h.store }));
vi.mock('../../state/useChipContextMenu', () => ({ useChipContextMenu: () => ({}) }));
vi.mock('../../state/dialogStateContext', () => ({ useDialogState: () => h.dialogs }));
vi.mock('../../state/useDayLogSummaries', () => ({
  useDayLogSummaries: () => ({ symbolsFor: () => '', spokenFor: () => '' }),
}));
vi.mock('../../state/useDayMarkers', () => ({ useDayMarkers: () => ({ markers: [] }) }));
vi.mock('../../state/dayMarkersChanged', () => ({ useDayMarkersChanged: () => {} }));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('../DayCheckInButton', () => ({ DayCheckInButton: () => null }));
vi.mock('../BacklogRail', () => ({ BacklogRail: () => null }));
vi.mock('../GroupSuggestionNotice', () => ({ GroupSuggestionNotice: () => null }));
vi.mock('../ExceptionsLossQuestion', () => ({
  useExceptionsLossQuestion: () => ({ ask: async () => true, dialog: null }),
}));

const CALENDAR = { id: 'cal-1', name: 'Privat', read_only: false } as Calendar;
const EVENT = anEvent();
const VIEWS = {
  day: async () => (await import('./DayView')).DayView,
  week: async () => (await import('./WeekView')).WeekView,
  month: async () => (await import('./MonthView')).MonthView,
  agenda: async () => (await import('./AgendaView')).AgendaView,
};
const SAVED = 'Wartet.';

beforeEach(() => {
  document.body.innerHTML = '';
  Element.prototype.scrollIntoView = () => {};
  h.store.calendars = [CALENDAR];
  h.events.events = [EVENT];
  h.events.calendarById = new Map([[CALENDAR.id, CALENDAR]]);
  h.dayViewMode = 'list';
  h.announce.mockReset();
  h.dialogs.invalidateData.mockReset();
  h.invoke.mockReset().mockImplementation((command: string, args?: Record<string, unknown>) => {
    if (command === 'remove_event') return Promise.resolve(h.steps.shift());
    if (command === 'waiting_words') {
      const taken = args as Parameters<typeof waitingHost.waiting_words>[0];
      return Promise.resolve(waitingHost.waiting_words(taken));
    }
    if (command === 'update_event') {
      return Promise.resolve({ ...(args?.event as CalendarEvent), pending: 'not_sent' });
    }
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

describe('an event dragged while its provider cannot be reached', () => {
  const dropOn = async (target: Element | undefined | null) => {
    if (!target) throw new Error('nowhere to drop');
    h.changes = [aChange({ kind: 'edit_event' })];
    const payload = JSON.stringify(EVENT);
    const dataTransfer = {
      getData: (type: string) => (type === 'application/aperio-event' ? payload : ''),
      types: ['application/aperio-event'],
    };
    await act(async () => {
      fireEvent.drop(target, { dataTransfer });
    });
    await waitFor(() => expect(h.dialogs.invalidateData).toHaveBeenCalledTimes(1));
    expect(h.announce).toHaveBeenCalledTimes(1);
    return h.announce.mock.calls[0][0] as string;
  };

  it('is said in the week view', async () => {
    const container = await show('week');
    const cells = [...container.querySelectorAll('.week-grid__cell')];
    const cell = cells.find((one) => one.getAttribute('aria-label')?.includes('23. Dezember'));
    const said = await dropOn(cell);
    expect(said).toMatch(/„Zahnarzt“ auf .*23\. Dezember 2026.* verschoben/);
    expect(said.endsWith(` ${SAVED}`)).toBe(true);
  });

  it('is said in the month view', async () => {
    const container = await show('month');
    const cells = [...container.querySelectorAll('.month-grid__cell')];
    const cell = cells.find(
      (one) => one.querySelector('.month-grid__date')?.textContent === '23',
    );
    const said = await dropOn(cell);
    expect(said).toMatch(/„Zahnarzt“ auf .*23\. Dezember 2026.* verschoben/);
    expect(said.endsWith(` ${SAVED}`)).toBe(true);
  });

  it('is said in the day view', async () => {
    h.dayViewMode = 'grid';
    const container = await show('day');
    // Without a layout every point of the grid is its first minute.
    const said = await dropOn(container.querySelector('.day-list'));
    expect(said).toMatch(/„Zahnarzt“ auf .*24\. Dezember 2026.*00:00/);
    expect(said.endsWith(` ${SAVED}`)).toBe(true);
  });
});
