import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { TASK_RECURRENCE_DEFAULT, toBackend } from '@aperio/shared';

import type { Calendar, CalendarEvent, Task, TaskList } from '../../api/types';
import type { WeekStart } from '../../state/viewMath';
import { deletionAsked } from '../../testing/taskStatus';

/**
 * "Zur aktuellen Aufgabe" on a preview of a recurring task in the week and
 * month grids (TODO B14, from #310): the jump used to move the view only,
 * and the selection fell onto the day cell, where Delete did nothing without
 * a word. Now the real task is selected, and Delete, Enter and Space act on
 * it at once — also when the day's events arrive after the jump.
 */

const h = vi.hoisted(() => {
  type State = {
    anchor: Date;
    pageTurn: number;
    weekStartsOn: WeekStart;
    weekNumbers: boolean;
  };
  let state: State = {
    anchor: new Date(2026, 10, 11),
    pageTurn: 0,
    weekStartsOn: 1,
    weekNumbers: true,
  };
  const listeners = new Set<() => void>();
  const set = (patch: Partial<State>) => {
    state = { ...state, ...patch };
    listeners.forEach((l) => l());
  };
  const viewState = {
    get: () => state,
    set,
    subscribe: (l: () => void) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    snapshot: null as unknown,
    snapshotOf: null as State | null,
    actions: {
      setAnchor: (d: Date) => set({ anchor: d }),
      goPrev: () => {},
      goNext: () => {},
    },
  };
  const store = {
    calendars: [],
    colorLabels: [],
    sectionColorById: new Map(),
    sectionsByList: {},
    loadSections: () => {},
    needSections: () => {},
    taskLists: [] as unknown[],
    selectedCalendarIds: new Set<string>(),
  };
  const invalidateData = vi.fn();
  const openTaskDialog = vi.fn();
  const dialogState = {
    openEventDialog: () => {},
    openTaskDialog,
    openCreateChooser: () => {},
    invalidateData,
    dataVersion: 0,
  };
  const noEvents = { events: [] as unknown[], calendarById: new Map(), loading: false };
  const events = { current: noEvents, none: noEvents };
  const tasks = { tasks: [] as unknown[], taskListById: new Map() };
  const announce = vi.fn();
  const invoke = vi.fn(async (command: string, _args?: unknown): Promise<unknown> =>
    command === 'delete_task' ? (await import('../../testing/taskStatus')).TASK_GONE : [],
  );
  /** The jump the projection menu was handed, as the view built it. */
  const jump = { goToDay: null as ((day: Date) => void) | null, series: null as unknown };
  return {
    viewState,
    store,
    dialogState,
    invalidateData,
    openTaskDialog,
    events,
    tasks,
    announce,
    invoke,
    jump,
  };
});

vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../state/viewStateContext', async () => {
  const { useSyncExternalStore } = await import('react');
  const vs = h.viewState;
  const snapshot = () => {
    const state = vs.get();
    if (vs.snapshotOf !== state) {
      vs.snapshotOf = state;
      vs.snapshot = { ...state, ...vs.actions };
    }
    return vs.snapshot;
  };
  return { useViewState: () => useSyncExternalStore(vs.subscribe, snapshot) };
});
vi.mock('../../state/useCalendarView', async () => {
  const { showing } = await import('../../testing/calendarWindow');
  return { useCalendarView: () => showing(h.events.current) };
});
vi.mock('../../state/useTasks', () => ({ useTasks: () => h.tasks }));
vi.mock('../../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({
    visualEffortSizing: false,
    priorityScale: 'three',
    dayViewMode: 'list',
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
vi.mock('../../state/useChipContextMenu', () => ({
  useChipContextMenu: () => ({
    openForEvent: () => {},
    openForTask: () => {},
    openForTaskProjection: (series: unknown, goToDay: (day: Date) => void) => {
      h.jump.series = series;
      h.jump.goToDay = goToDay;
    },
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

/** A weekly task whose current row is on Wednesday, 4 November. */
const TASK = {
  id: 't-1',
  list_id: 'L1',
  parent_id: null,
  title: 'Bericht',
  description: null,
  status: 'open',
  priority: 'medium',
  effort: 'medium',
  scheduled_date: '2026-11-04',
  scheduled_time: null,
  scheduled_end_time: null,
  deadline_date: null,
  deadline_time: null,
  deadline_reminder_days: null,
  recurrence: toBackend({ ...TASK_RECURRENCE_DEFAULT, freq: 'WEEKLY' }),
  resurface_date: null,
  series_id: null,
  section_id: null,
  color_label: null,
  reminders: [],
  assignees: [],
  sound: null,
  completed_at: null,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  etag: null,
} as unknown as Task;

const WORK = { id: 'work', name: 'Arbeit', read_only: false } as unknown as Calendar;
function meeting(id: string, hour: number): CalendarEvent {
  return {
    id,
    calendar_id: WORK.id,
    title: `Planung ${hour}`,
    description: null,
    location: null,
    start: new Date(2026, 10, 4, hour, 0).toISOString(),
    end: new Date(2026, 10, 4, hour, 30).toISOString(),
    all_day: false,
    recurrence: null,
    color_label: null,
    reminders: [],
    attendees: [],
    organizer: null,
    organized_elsewhere: false,
  } as unknown as CalendarEvent;
}

beforeEach(() => {
  const list = { id: 'L1', name: 'Arbeit', read_only: false } as unknown as TaskList;
  h.store.taskLists = [list];
  h.tasks.tasks = [TASK];
  h.tasks.taskListById = new Map([[list.id, list]]);
  h.events.current = h.events.none;
  h.announce.mockReset();
  h.invalidateData.mockReset();
  h.openTaskDialog.mockReset();
  h.invoke.mockClear();
  h.jump.goToDay = null;
  h.jump.series = null;
});

afterEach(() => {
  document.body.innerHTML = '';
});

const VIEWS = {
  week: async () => (await import('./WeekView')).WeekView,
  month: async () => (await import('./MonthView')).MonthView,
};

const grid = () => screen.getByRole('grid');
function activeName(): string {
  const id = grid().getAttribute('aria-activedescendant');
  return document.getElementById(id ?? '')?.getAttribute('aria-label') ?? '';
}
function press(key: string, init: Partial<KeyboardEventInit> = {}) {
  act(() => grid().focus());
  fireEvent.keyDown(grid(), { key, ...init });
}

/** Render on `anchor`, Tab onto the preview there, open its menu and jump. */
async function jumpFromPreview(view: keyof typeof VIEWS, anchor: Date) {
  h.viewState.set({ anchor });
  const View = await VIEWS[view]();
  const rendered = render(<View />);
  await act(async () => {});
  press('Tab');
  expect(activeName()).toMatch(/Bericht/);
  press('F10', { shiftKey: true });
  await waitFor(() => expect(h.jump.goToDay).not.toBeNull());
  expect((h.jump.series as Task).id).toBe('t-1');
  act(() => h.jump.goToDay?.(new Date(2026, 10, 4)));
  return { View, rendered };
}

const deletes = () => h.invoke.mock.calls.filter(([command]) => command === 'delete_task');

// `fromDay` lies in the period of 4 November (a daily task in the week view,
// so its preview stands in the same week and the jump changes the day column;
// review round 1), `otherPeriod` in the next but one.
describe.each([
  ['week', new Date(2026, 10, 6), new Date(2026, 10, 18), 'DAILY'],
  ['month', new Date(2026, 10, 25), new Date(2026, 11, 2), 'WEEKLY'],
] as const)('"Zur aktuellen Aufgabe" in the %s view', (view, fromDay, otherPeriod, freq) => {
  beforeEach(() => {
    h.tasks.tasks = [
      { ...TASK, recurrence: toBackend({ ...TASK_RECURRENCE_DEFAULT, freq }) } as Task,
    ];
  });

  it('selects the real task, which Delete then asks about and deletes', async () => {
    await jumpFromPreview(view, fromDay);
    expect(activeName()).toMatch(/Bericht/);
    press('Delete');
    const question = await screen.findByRole('dialog', { name: 'Aufgabe löschen' });
    expect(question.textContent).toMatch(/Bericht/);
    fireEvent.click(screen.getByRole('button', { name: /^löschen$|^bestätigen$/i }));
    await waitFor(() => expect(h.invalidateData).toHaveBeenCalledTimes(1));
    expect(deletes().map(([, args]) => deletionAsked(args).task.id)).toEqual(['t-1']);
  });

  it('opens the real task on Enter', async () => {
    await jumpFromPreview(view, fromDay);
    press('Enter');
    expect(h.openTaskDialog).toHaveBeenCalledWith(expect.objectContaining({ id: 't-1' }));
  });

  it('selects it after a jump into another period too', async () => {
    await jumpFromPreview(view, otherPeriod);
    expect(activeName()).toMatch(/Bericht/);
  });

  it('stays on the task while the day’s events arrive after the jump', async () => {
    h.events.current = { events: [], calendarById: new Map(), loading: true };
    const { View, rendered } = await jumpFromPreview(view, fromDay);
    expect(activeName()).toMatch(/Bericht/);
    h.events.current = {
      events: [meeting('m8', 8), meeting('m9', 9)],
      calendarById: new Map([[WORK.id, WORK]]),
      loading: false,
    };
    rendered.rerender(<View />);
    expect(activeName()).toMatch(/Bericht/);
    expect(activeName()).not.toMatch(/Planung/);
  });

  it('lets an arrow key move on, and the jump does not take it back later', async () => {
    h.events.current = { events: [], calendarById: new Map(), loading: true };
    const { View, rendered } = await jumpFromPreview(view, fromDay);
    press('ArrowRight');
    expect(activeName()).not.toMatch(/Bericht/);
    h.events.current = {
      events: [meeting('m8', 8)],
      calendarById: new Map([[WORK.id, WORK]]),
      loading: false,
    };
    rendered.rerender(<View />);
    // Back on the jump's day, now with its rows: the move ended the jump, so
    // nothing picks the task again (review round 1).
    press('ArrowLeft');
    expect(activeName()).not.toMatch(/Bericht/);
  });
});
