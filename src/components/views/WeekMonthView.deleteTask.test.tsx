import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { Task, TaskList } from '../../api/types';
import { refused } from '../../testing/removals';
import { SURE, asksFirst, isDone, wentOut } from '../../testing/taskActions';
import { storedSettings } from '../../testing/settings';

/**
 * The Delete key on a task in the week and month grids (Toni, 2026-12-16):
 * Tab steps onto the day's first entry, and Delete on a task there asks, as
 * in the tasks view, and deletes. Why it cannot be is said, nothing asked.
 */

const h = vi.hoisted(() => {
  const viewState = {
    anchor: new Date(2026, 10, 4),
    pageTurn: 0,
    setAnchor: (d: Date) => {
      viewState.anchor = d;
    },
    goPrev: () => {},
    goNext: () => {},
  };
  const store = {
    calendars: [],
    colorLabels: [],
    taskLists: [] as unknown[],
    selectedCalendarIds: new Set<string>(),
  };
  const invalidateData = vi.fn();
  const dialogState = {
    openEventDialog: () => {},
    openTaskDialog: () => {},
    openCreateChooser: () => {},
    invalidateData,
    dataVersion: 0,
  };
  const tasks = { tasks: [] as unknown[], taskListById: new Map() };
  const announce = vi.fn();
  const invoke = vi.fn<[string, unknown?], Promise<unknown>>();
  return { viewState, store, dialogState, invalidateData, tasks, announce, invoke };
});

vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../state/viewStateContext', () => ({ useViewState: () => h.viewState }));
vi.mock('../../state/useCalendarView', async () => {
  const { showing } = await import('../../testing/calendarWindow');
  return {
    useCalendarView: () =>
      showing({ events: [], calendarById: new Map(), loading: false }),
  };
});
vi.mock('../../state/useTasks', () => ({ useTasks: () => h.tasks }));

vi.mock('../../state/currentUser', () => ({ useCurrentUserByList: () => ({}) }));
vi.mock('../../state/useTaskListShowCompleted', () => ({
  useTaskListShowCompleted: () => ({ shouldShow: () => false }),
}));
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
vi.mock('../ExceptionsLossQuestion', () => ({
  useExceptionsLossQuestion: () => ({ ask: async () => true, dialog: null }),
}));

const DELETES = asksFirst(SURE, isDone('„Bericht“ gelöscht.'));

const TASK = {
  id: 't-1',
  list_id: 'L1',
  parent_id: null,
  title: 'Bericht',
  description: null,
  status: 'open',
  priority: 'medium',
  due: null,
  scheduled_date: '2026-11-04',
  resurface_date: null,
  section_id: null,
  color_label: null,
  reminders: [],
  assignees: [],
  completed_at: null,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
} as unknown as Task;

function useList() {
  const list = { id: 'L1', name: 'Arbeit' } as unknown as TaskList;
  h.store.taskLists = [list];
  h.tasks.tasks = [TASK];
  h.tasks.taskListById = new Map([[list.id, list]]);
}

beforeEach(() => storedSettings({ dayViewMode: 'list' }));

beforeEach(() => {
  h.viewState.anchor = new Date(2026, 10, 4);
  h.announce.mockReset();
  h.invalidateData.mockReset();
  h.invoke.mockReset().mockImplementation(async (command, args) =>
    command === 'delete_task' ? DELETES(args) : [],
  );
  document.body.innerHTML = '';
});

const VIEWS = {
  week: async () => (await import('./WeekView')).WeekView,
  month: async () => (await import('./MonthView')).MonthView,
};

/** Tab onto the anchor day's first entry, the task, and press Delete. */
async function pressDeleteOnTheTask(view: keyof typeof VIEWS) {
  const View = await VIEWS[view]();
  render(<View />);
  await act(async () => {});
  const grid = screen.getByRole('grid');
  act(() => grid.focus());
  fireEvent.keyDown(grid, { key: 'Tab' });
  const id = grid.getAttribute('aria-activedescendant');
  expect(document.getElementById(id ?? '')?.getAttribute('aria-label')).toMatch(/Bericht/);
  fireEvent.keyDown(grid, { key: 'Delete' });
}

describe.each(['week', 'month'] as const)('the Delete key on a task in the %s view', (view) => {
  it('asks, then deletes the task', async () => {
    useList();
    await pressDeleteOnTheTask(view);
    await screen.findByRole('dialog', { name: 'Aufgabe löschen' });
    expect(wentOut(h.invoke.mock.calls, 'delete_task')).toEqual([]);
    fireEvent.click(screen.getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(h.invalidateData).toHaveBeenCalledTimes(1));
    const gone = wentOut(h.invoke.mock.calls, 'delete_task');
    expect(gone.map(({ deletion }) => deletion.task.id)).toEqual(['t-1']);
  });

  it('says why a task cannot be deleted, and asks nothing', async () => {
    useList();
    const why = '„Bericht“ steht in einer Liste, die Aperio nicht bearbeiten kann.';
    h.invoke.mockResolvedValue(refused(why));
    await pressDeleteOnTheTask(view);
    await waitFor(() => expect(h.announce).toHaveBeenCalledWith(why));
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
