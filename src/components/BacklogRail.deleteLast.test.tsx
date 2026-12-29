import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { Task, TaskList } from '../api/types';
import { deletionAsked } from '../testing/taskStatus';

/**
 * Delete on the backlog's last task (review round 2 of #310): the list
 * leaves the page once the data reads again, and the focus would fall on
 * the page outside the app, where NVDA says nothing. It lands on the rail's
 * "empty" line instead, which says the backlog is empty. And back (round 3):
 * a task that arrives while the empty line has the focus brings the list,
 * which takes it; a list that leaves with its Delete question open hands the
 * focus on as well.
 */

const LIST = { id: 'L1', name: 'Arbeit', read_only: false } as unknown as TaskList;
const TASK = {
  id: 't-1',
  list_id: 'L1',
  parent_id: null,
  title: 'Steuer',
  description: null,
  status: 'open',
  priority: 'medium',
  effort: 'medium',
  scheduled_date: null,
  deadline_date: null,
  section_id: null,
  color_label: null,
  reminders: [],
  assignees: [],
  created_at: '2026-07-01T08:00:00Z',
  updated_at: '2026-07-01T08:00:00Z',
} as unknown as Task;

const WITH_TASK = () => ({ tasks: [TASK], taskListById: new Map([[LIST.id, LIST]]) });
const EMPTY = () => ({ tasks: [] as Task[], taskListById: new Map([[LIST.id, LIST]]) });

const h = vi.hoisted(() => ({
  tasks: { tasks: [] as Task[], taskListById: new Map() },
  invoke: vi.fn(async (command: string, _args?: unknown): Promise<unknown> =>
    command === 'delete_task' ? (await import('../testing/taskStatus')).TASK_GONE : null,
  ),
  invalidateData: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/useTasks', () => ({ useTasks: () => h.tasks }));
vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => ({
    colorLabels: [],
    sectionsByList: { L1: [] },
    loadSections: () => Promise.resolve(),
    needSections: () => {},
    taskLists: [LIST],
    selectedTaskListIds: new Set(['L1']),
    sectionColorById: new Map(),
  }),
}));
vi.mock('../state/useBacklogLists', () => ({
  useBacklogLists: () => ({ shows: () => true, hidden: new Set() }),
}));
vi.mock('../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({ visualEffortSizing: false, priorityScale: 'three' }),
}));
vi.mock('../state/useBacklogWidth', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../state/useBacklogWidth')>()),
  useBacklogWidth: () => ({ width: 280, setWidth: () => {} }),
}));
vi.mock('../state/viewStateContext', () => ({
  useViewState: () => ({ weekStartsOn: 1, weekNumbers: true }),
}));
vi.mock('../state/useChipContextMenu', () => ({
  useChipContextMenu: () => ({ openForTask: () => Promise.resolve() }),
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    openTaskDialog: () => {},
    openPlanTask: () => {},
    invalidateData: h.invalidateData,
  }),
}));
vi.mock('../hooks/useCurrentDayKey', () => ({ useCurrentDayKey: () => '2026-12-16' }));

afterEach(() => {
  document.body.innerHTML = '';
  vi.clearAllMocks();
});

describe('Delete on the backlog rail’s last task', () => {
  it('leaves the focus on the rail, which says the backlog is empty', async () => {
    h.tasks = { tasks: [TASK], taskListById: new Map([[LIST.id, LIST]]) };
    const { BacklogRail } = await import('./BacklogRail');
    const view = render(<BacklogRail />);
    const list = screen.getByRole('listbox');
    act(() => list.focus());
    fireEvent.keyDown(list, { key: 'Delete' });
    fireEvent.click(await screen.findByRole('button', { name: /^löschen$|^bestätigen$/i }));
    await waitFor(() => expect(h.invalidateData).toHaveBeenCalledTimes(1));
    const asked = h.invoke.mock.calls.filter(([command]) => command === 'delete_task');
    expect(asked.map(([, args]) => deletionAsked(args).task.id)).toEqual(['t-1']);
    // The data reads again: the task is gone.
    h.tasks = { tasks: [], taskListById: new Map([[LIST.id, LIST]]) };
    act(() => view.rerender(<BacklogRail />));
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(document.activeElement?.textContent).toBe('Keine Aufgaben im Backlog.');
  });

  it('leaves the focus where it is when it was not in the list', async () => {
    h.tasks = { tasks: [TASK], taskListById: new Map([[LIST.id, LIST]]) };
    const { BacklogRail } = await import('./BacklogRail');
    const view = render(<BacklogRail />);
    const outside = document.createElement('button');
    document.body.appendChild(outside);
    act(() => outside.focus());
    h.tasks = { tasks: [], taskListById: new Map([[LIST.id, LIST]]) };
    act(() => view.rerender(<BacklogRail />));
    expect(document.activeElement).toBe(outside);
  });

  it('leaves the focus on the page when it was there, not in the list', async () => {
    h.tasks = WITH_TASK();
    const { BacklogRail } = await import('./BacklogRail');
    const view = render(<BacklogRail />);
    expect(document.activeElement).toBe(document.body);
    h.tasks = EMPTY();
    act(() => view.rerender(<BacklogRail />));
    expect(document.activeElement).toBe(document.body);
  });

  it('hands the focus to the list when a task arrives on the empty line', async () => {
    h.tasks = EMPTY();
    const { BacklogRail } = await import('./BacklogRail');
    const view = render(<BacklogRail />);
    const empty = screen.getByText('Keine Aufgaben im Backlog.');
    act(() => empty.focus());
    expect(document.activeElement).toBe(empty);
    // A sync brings an undated task. (Alt+N from the empty line returns
    // through the dialog's own restore: DialogStateFocus.test.tsx.)
    h.tasks = WITH_TASK();
    act(() => view.rerender(<BacklogRail />));
    expect(document.activeElement).toBe(screen.getByRole('listbox'));
  });

  it('hands the focus on when the list leaves with its Delete question open', async () => {
    h.tasks = WITH_TASK();
    const { BacklogRail } = await import('./BacklogRail');
    const view = render(<BacklogRail />);
    const list = screen.getByRole('listbox');
    act(() => list.focus());
    fireEvent.keyDown(list, { key: 'Delete' });
    await screen.findByRole('button', { name: /^löschen$|^bestätigen$/i });
    expect(list.contains(document.activeElement)).toBe(false);
    // Before the answer, another device completes the task.
    h.tasks = EMPTY();
    act(() => view.rerender(<BacklogRail />));
    // The question's own restore (a microtask, to the list that is gone)
    // has run too.
    await act(async () => {});
    expect(screen.queryByRole('button', { name: /^löschen$|^bestätigen$/i })).toBeNull();
    expect(document.activeElement?.textContent).toBe('Keine Aufgaben im Backlog.');
  });
});
