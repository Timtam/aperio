import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { Task, TaskList } from '../../api/types';
import { deletionAsked } from '../../testing/taskStatus';

/**
 * The Delete key on a task in the day view (Toni, 2026-12-16): it used to
 * delete only events; on a task it now asks, as in the tasks view, and
 * deletes. A task in a list Aperio cannot edit is said, and nothing asked.
 */

const h = vi.hoisted(() => {
  const viewState = {
    anchor: new Date(2026, 10, 3),
    pageTurn: 0,
    weekStartsOn: 1,
    weekNumbers: true,
    setAnchor: () => {},
    goPrev: () => {},
    goNext: () => {},
    jumpToToday: () => {},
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
  const dialogState = {
    openEventDialog: () => {},
    openTaskDialog: () => {},
    openMoveCopy: () => {},
    openCreateChooser: () => {},
    invalidateData,
    stepWriteWait: () => async <T,>(_inSteps: boolean, write: () => Promise<T>) => write(),
    dataVersion: 0,
  };
  const tasks = { tasks: [] as unknown[], taskListById: new Map() };
  const announce = vi.fn();
  const invoke = vi.fn(async (command: string, _args?: unknown): Promise<unknown> =>
    command === 'delete_task' ? (await import('../../testing/taskStatus')).TASK_GONE : [],
  );
  return { viewState, store, dialogState, invalidateData, tasks, announce, invoke };
});

vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../api/client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../api/client')>()),
  getDayLog: () => Promise.resolve(null),
}));
vi.mock('../../state/viewStateContext', () => ({ useViewState: () => h.viewState }));
vi.mock('../../state/useEvents', () => ({
  useEvents: () => ({ events: [], calendarById: new Map(), loading: false }),
}));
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
    openForTaskProjection: () => {},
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

const TASK = {
  id: 't-1',
  list_id: 'L1',
  parent_id: null,
  title: 'Bericht',
  description: null,
  status: 'open',
  priority: 'medium',
  due: null,
  scheduled_date: '2026-11-03',
  resurface_date: null,
  section_id: null,
  color_label: null,
  reminders: [],
  assignees: [],
  completed_at: null,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
} as unknown as Task;

function useList(readOnly: boolean) {
  const list = { id: 'L1', name: 'Arbeit', read_only: readOnly } as unknown as TaskList;
  h.store.taskLists = [list];
  h.tasks.tasks = [TASK];
  h.tasks.taskListById = new Map([[list.id, list]]);
}

beforeEach(() => {
  h.announce.mockReset();
  h.invalidateData.mockReset();
  h.invoke.mockClear();
  document.body.innerHTML = '';
});

async function pressDeleteOnTheTask() {
  const { DayView } = await import('./DayView');
  render(<DayView />);
  await act(async () => {});
  const list = screen.getByRole('listbox');
  act(() => list.focus());
  const id = list.getAttribute('aria-activedescendant');
  expect(document.getElementById(id ?? '')?.getAttribute('aria-label')).toMatch(/Bericht/);
  fireEvent.keyDown(list, { key: 'Delete' });
}

const deletes = () => h.invoke.mock.calls.filter(([command]) => command === 'delete_task');

describe('the Delete key on a task in the day view', () => {
  it('asks, then deletes the task', async () => {
    useList(false);
    await pressDeleteOnTheTask();
    const question = await screen.findByRole('dialog', { name: 'Aufgabe löschen' });
    expect(question.textContent).toMatch(/Bericht/);
    expect(deletes()).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: /^löschen$|^bestätigen$/i }));
    await waitFor(() => expect(h.invalidateData).toHaveBeenCalledTimes(1));
    expect(deletes().map(([, args]) => deletionAsked(args).task.id)).toEqual(['t-1']);
    expect(h.announce).toHaveBeenCalledWith(expect.stringMatching(/Bericht/));
  });

  it('says a task in a read-only list cannot be deleted, and asks nothing', async () => {
    useList(true);
    await pressDeleteOnTheTask();
    expect(h.announce).toHaveBeenCalledWith(
      '„Bericht“ steht in einer Liste, die Aperio nicht bearbeiten kann. Es wurde nichts gelöscht.',
    );
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(deletes()).toHaveLength(0);
  });
});
