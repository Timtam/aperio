import { act, fireEvent, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import '../../api/host';
import { brought, droppedBy } from '@aperio/shared/testing/bringing';
import { anEvent } from '@aperio/shared/testing/items';
import { storedSettings } from '../../testing/settings';

// An event let go on a day of the month view, or of the week view without its hours: it keeps
// its time of day there. What the drop does is tested in `useEventDrop.test.tsx`.

const h = vi.hoisted(() => {
  const viewState = {
    anchor: new Date(2026, 4, 15),
    pageTurn: 0,
    setAnchor: () => {},
    goPrev: () => {},
    goNext: () => {},
  };
  const store = {
    calendars: [],
    colorLabels: [],
    selectedCalendarIds: new Set<string>(),
  };
  const dialogState = {
    openEventDialog: () => {},
    openTaskDialog: () => {},
    openCreateChooser: () => {},
    invalidateData: () => {},
    dataVersion: 0,
  };
  const events = { events: [] as unknown[], calendarById: new Map(), loading: false };
  const tasks = { tasks: [], taskListById: new Map() };
  const invoke = vi.fn<[string, unknown?], Promise<unknown>>();
  return { viewState, store, dialogState, events, tasks, announce: vi.fn(), invoke };
});

vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../state/viewStateContext', () => ({ useViewState: () => h.viewState }));
vi.mock('../../state/useCalendarView', async () => {
  const { showing } = await import('@aperio/shared/testing/calendarWindow');
  return { useCalendarView: () => showing({ ...h.events, ...h.tasks }) };
});
vi.mock('../../state/useTaskStatusToggle', () => ({ useTaskStatusToggle: () => () => {} }));
vi.mock('../../state/calendarStoreContext', () => ({ useCalendarStore: () => h.store }));
vi.mock('../../state/useChipContextMenu', () => ({
  useChipContextMenu: () => ({
    openForEvent: () => {},
    openForTask: () => {},
    openForTaskProjection: () => {},
  }),
}));
vi.mock('../../state/dialogStateContext', () => ({ useDialogState: () => h.dialogState }));
vi.mock('../../state/useDayLogSummaries', () => ({
  useDayLogSummaries: () => ({ symbolsFor: () => '', spokenFor: () => '' }),
}));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('../DayCheckInButton', () => ({ DayCheckInButton: () => null }));
vi.mock('../BacklogRail', () => ({ BacklogRail: () => null }));

import { MonthView } from './MonthView';
import { WeekView } from './WeekView';

beforeEach(async () => {
  await storedSettings({ dayViewMode: 'list', weekNumbers: false });
  h.invoke.mockImplementation(async (name) =>
    name === 'drop_event' ? brought('Verschoben.') : [],
  );
});

afterEach(() => {
  document.body.innerHTML = '';
  vi.clearAllMocks();
});

const CALL = anEvent({ id: 'p1', calendar_id: 'work', title: 'Call' });

const dayOf = (cells: Iterable<HTMLElement>, is: (cell: HTMLElement) => boolean) => {
  const cell = [...cells].find(is);
  if (!cell) throw new Error('no cell for 14 May');
  return cell;
};
const VIEWS = [
  {
    name: 'month',
    View: MonthView,
    the14th: (root: HTMLElement) =>
      dayOf(
        root.querySelectorAll<HTMLElement>('.month-grid__cell'),
        (cell) => cell.querySelector('.month-grid__date')?.textContent === '14',
      ),
  },
  {
    name: 'week',
    View: WeekView,
    the14th: (root: HTMLElement) =>
      dayOf(
        root.querySelectorAll<HTMLElement>('.week-grid__cell'),
        (cell) => cell.getAttribute('aria-label')?.includes('14. Mai 2026') === true,
      ),
  },
];

describe.each(VIEWS)('a drop on a day in the $name view', ({ View, the14th }) => {
  it('names the day and no time', async () => {
    const { container } = render(<View />);
    const store = new Map([['application/aperio-event', JSON.stringify(CALL)]]);
    const dataTransfer = {
      getData: (type: string) => store.get(type) ?? '',
      types: [...store.keys()],
    };
    await act(async () => {
      fireEvent.drop(the14th(container), { dataTransfer });
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(droppedBy(h.invoke.mock.calls)).toMatchObject([
      { event_id: 'p1', to: { day: '2026-05-14', minute: null } },
    ]);
    expect(h.announce).toHaveBeenCalledWith('Verschoben.');
  });
});
