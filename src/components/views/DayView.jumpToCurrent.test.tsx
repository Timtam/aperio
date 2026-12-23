import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { TASK_RECURRENCE_DEFAULT, toBackend } from '@aperio/shared';

import type { Calendar, CalendarEvent, Task, TaskList } from '../../api/types';
import type { WeekStart } from '../../state/viewMath';

/**
 * "Zur aktuellen Aufgabe" in the day view (TODO B14, from #310). The cursor
 * was parked on the real row at the first match: on a day not loaded yet the
 * untimed task is listed first and its events after, so the cursor ended up
 * on an event, and Delete offered to delete that. Now it follows the task,
 * as the week and month views do, until the user moves, the day changes or
 * the task leaves the day after it was found (review rounds 1 and 2).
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
      jumpToToday: () => {},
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
  const dialogState = {
    openEventDialog: () => {},
    openTaskDialog: () => {},
    openMoveCopy: () => {},
    openCreateChooser: () => {},
    invalidateData: () => {},
    stepWriteWait: () => async <T,>(_inSteps: boolean, write: () => Promise<T>) => write(),
    dataVersion: 0,
  };
  const noEvents = { events: [] as unknown[], calendarById: new Map(), loading: false };
  const events = { current: noEvents, none: noEvents };
  const tasks = { tasks: [] as unknown[], taskListById: new Map() };
  const announce = vi.fn();
  const jump = { goToDay: null as ((day: Date) => void) | null };
  return { viewState, store, dialogState, events, tasks, announce, jump };
});

vi.mock('@tauri-apps/api/core', () => ({ invoke: () => Promise.resolve([]) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../api/client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../api/client')>()),
  getDayLog: () => Promise.resolve(null),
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
vi.mock('../../state/useEvents', () => ({ useEvents: () => h.events.current }));
vi.mock('../../state/useEventGroups', () => ({
  useEventGroups: (events: unknown[]) => ({ groups: [], events }),
}));
vi.mock('../../state/useTasks', () => ({ useTasks: () => h.tasks }));
vi.mock('../../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({
    visualEffortSizing: false,
    dayViewMode: 'list',
    dayStartMin: 0,
    dayEndMin: 1440,
    priorityScale: 'three',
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
    openForTaskProjection: (_series: unknown, goToDay: (day: Date) => void) => {
      h.jump.goToDay = goToDay;
    },
  }),
}));
vi.mock('../../state/dialogStateContext', () => ({ useDialogState: () => h.dialogState }));
vi.mock('../../state/useDayMarkers', () => ({ useDayMarkers: () => ({ markers: [] }) }));
vi.mock('../../state/dayMarkersChanged', () => ({ useDayMarkersChanged: () => {} }));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('../GroupSuggestionNotice', () => ({ GroupSuggestionNotice: () => null }));
vi.mock('../DayLogDialog', () => ({ DayLogDialog: () => null }));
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
function meeting(id: string, title: string, hour: number): CalendarEvent {
  return {
    id,
    calendar_id: WORK.id,
    title,
    description: null,
    location: null,
    start: new Date(2026, 10, 4, hour, 0).toISOString(),
    end: new Date(2026, 10, 4, hour + 1, 0).toISOString(),
    all_day: false,
    recurrence: null,
    color_label: null,
    reminders: [],
    attendees: [],
    organizer: null,
    organized_elsewhere: false,
  } as unknown as CalendarEvent;
}
const loaded = (...events: CalendarEvent[]) => ({
  events,
  calendarById: new Map([[WORK.id, WORK]]),
  loading: false,
});
const stillLoading = (...events: CalendarEvent[]) => ({ ...loaded(...events), loading: true });

beforeEach(() => {
  h.viewState.set({ anchor: new Date(2026, 10, 11), pageTurn: 0 });
  const list = { id: 'L1', name: 'Arbeit', read_only: false } as unknown as TaskList;
  h.store.taskLists = [list];
  h.tasks.tasks = [TASK];
  h.tasks.taskListById = new Map([[list.id, list]]);
  h.events.current = h.events.none;
  h.announce.mockReset();
  h.jump.goToDay = null;
  document.body.innerHTML = '';
});

const list = () => screen.getByRole('listbox');
function activeName(): string {
  const id = list().getAttribute('aria-activedescendant');
  return document.getElementById(id ?? '')?.getAttribute('aria-label') ?? '';
}
function press(key: string, init: Partial<KeyboardEventInit> = {}) {
  act(() => list().focus());
  fireEvent.keyDown(list(), { key, ...init });
}

/** On Wednesday 11, the preview's menu, then the jump with the day's events
 *  as `onArrival` has them. */
async function jump(onArrival: typeof h.events.current) {
  const { DayView } = await import('./DayView');
  const view = render(<DayView />);
  await act(async () => {});
  expect(activeName()).toMatch(/Bericht/);
  press('F10', { shiftKey: true });
  await waitFor(() => expect(h.jump.goToDay).not.toBeNull());
  h.events.current = onArrival;
  // Async: the new day's log read resolves after the jump; flushing it
  // here keeps its state update inside act.
  await act(async () => h.jump.goToDay?.(new Date(2026, 10, 4)));
  return { view, DayView };
}

describe('"Zur aktuellen Aufgabe" in the day view', () => {
  it('lands on the real task, without the date the jump already said', async () => {
    await jump(loaded(meeting('m9', 'Review', 9)));
    expect(activeName()).toMatch(/Bericht/);
    expect(activeName()).not.toMatch(/November/);
  });

  it('stays on the task while the events of a day not loaded yet arrive', async () => {
    const { view, DayView } = await jump(stillLoading());
    expect(activeName()).toMatch(/Bericht/);
    h.events.current = stillLoading(meeting('m9', 'Review', 9));
    view.rerender(<DayView />);
    h.events.current = loaded(meeting('m9', 'Review', 9), meeting('m14', 'Retro', 14));
    view.rerender(<DayView />);
    expect(activeName()).toMatch(/Bericht/);
    press('Delete');
    const question = await screen.findByRole('dialog', { name: 'Aufgabe löschen' });
    expect(question.textContent).toMatch(/Bericht/);
  });

  it('stays on the task when the reload behind a cached day adds an event', async () => {
    // A day served from the cache counts as loaded at once; the reload
    // behind it lands later (review round 1).
    const { view, DayView } = await jump(loaded(meeting('m9', 'Review', 9)));
    expect(activeName()).toMatch(/Bericht/);
    h.events.current = loaded(meeting('m8', 'Standup', 8), meeting('m9', 'Review', 9));
    view.rerender(<DayView />);
    expect(activeName()).toMatch(/Bericht/);
  });

  it('lets go when the day changes: back on the jump’s day, the task is not picked again', async () => {
    const { view, DayView } = await jump(stillLoading());
    expect(activeName()).toMatch(/Bericht/);
    act(() => h.viewState.set({ anchor: new Date(2026, 10, 5) }));
    h.events.current = loaded(meeting('m9', 'Review', 9));
    act(() => h.viewState.set({ anchor: new Date(2026, 10, 4) }));
    view.rerender(<DayView />);
    expect(activeName()).not.toMatch(/Bericht/);
  });

  it('lets go of a task that left the day after it was found', async () => {
    // As `following` does in the week view: found before and gone now
    // leaves a plain index (review round 2).
    const { view, DayView } = await jump(loaded());
    expect(activeName()).toMatch(/Bericht/);
    h.tasks.tasks = [];
    view.rerender(<DayView />);
    h.tasks.tasks = [TASK];
    h.events.current = loaded(meeting('m9', 'Review', 9));
    view.rerender(<DayView />);
    expect(activeName()).toMatch(/Review/);
  });

  it('keeps a move the user made while the day was loading', async () => {
    const { view, DayView } = await jump(stillLoading(meeting('m9', 'Review', 9)));
    expect(activeName()).toMatch(/Bericht/);
    press('ArrowUp');
    expect(activeName()).toMatch(/Review/);
    h.events.current = loaded(meeting('m9', 'Review', 9), meeting('m14', 'Retro', 14));
    view.rerender(<DayView />);
    expect(activeName()).toMatch(/Review/);
  });
});
