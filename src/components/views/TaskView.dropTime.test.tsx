import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { Task, TaskList } from '../../api/types';
import { familyMoved, moveAsked } from '../../testing/taskFamily';

/**
 * A task with a time dropped on a section of another list that keeps whole
 * days only: the time would be dropped without an error. The drop asks first,
 * as the editor, the sidebar and the move dialog do (review round 3).
 */

const invokeMock = vi.hoisted(() =>
  vi.fn((command: string, payload?: unknown) =>
    command === 'move_family'
      ? Promise.resolve(familyMoved(payload))
      : Promise.resolve(command === 'task_family' ? [] : null),
  ),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));

const TIMED_LIST = {
  id: 'L1',
  name: 'Erledigen',
  account_id: 'acc-caldav',
  task_capabilities: DEFAULT_TASK_CAPABILITIES,
} as unknown as TaskList;
const DAYS_LIST = {
  id: 'L2',
  name: 'Exchange-Aufgaben',
  account_id: 'acc-ews',
  task_capabilities: { ...DEFAULT_TASK_CAPABILITIES, task_time_of_day: false },
} as unknown as TaskList;
const task = (fields: Record<string, unknown>): Task =>
  ({
    parent_id: null,
    description: null,
    status: 'open',
    priority: 'medium',
    section_id: null,
    color_label: null,
    reminders: [],
    assignees: [],
    scheduled_date: null,
    scheduled_time: null,
    scheduled_end_time: null,
    deadline_date: null,
    deadline_time: null,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    ...fields,
  }) as unknown as Task;
/** A task at 10:00, in the list that keeps times. */
const TIMED = task({
  id: 't-1',
  list_id: 'L1',
  title: 'Arzt anrufen',
  scheduled_date: '2026-12-14',
  scheduled_time: '10:00:00',
});
/** One task in the other list's section, so the section shows. */
const THERE = task({ id: 't-2', list_id: 'L2', title: 'Bericht', section_id: 'S2' });
const TASKS = [TIMED, THERE];
const LISTS = new Map([
  [TIMED_LIST.id, TIMED_LIST],
  [DAYS_LIST.id, DAYS_LIST],
]);
vi.mock('../../state/useTasks', () => ({
  useTasks: () => ({ tasks: TASKS, taskListById: LISTS, loading: false }),
}));
const STORE = {
  colorLabels: [],
  sectionsByList: { L1: [], L2: [{ id: 'S2', list_id: 'L2', name: 'Später', color_label: null, order: 0 }] },
  loadSections: () => Promise.resolve(),
  needSections: () => {},
  sectionColorById: new Map(),
};
vi.mock('../../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({ visualEffortSizing: false, priorityScale: 'three' }),
}));
vi.mock('../../state/currentUser', () => ({ useCurrentUserByList: () => ({}) }));
vi.mock('../../state/useChipContextMenu', () => ({
  useChipContextMenu: () => ({
    openForEvent: () => Promise.resolve(),
    openForTask: () => Promise.resolve(),
    openForTaskProjection: () => Promise.resolve(),
  }),
}));
vi.mock('../../state/useTaskStatusToggle', () => ({ useTaskStatusToggle: () => () => {} }));
vi.mock('../../state/dialogStateContext', () => ({
  useDialogState: () => ({
    openTaskDialog: () => {},
    openMoveCopy: () => {},
    openPlanTask: () => {},
    openSectionDialog: () => {},
    invalidateData: () => {},
  }),
}));

beforeEach(() => {
  localStorage.setItem('aperio.tasks.groupBy', 'list');
});
afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  localStorage.removeItem('aperio.tasks.groupBy');
});

const moves = () => invokeMock.mock.calls.filter(([command]) => command === 'move_family');

async function dropOnLater(dropped = TIMED) {
  const { TaskView } = await import('./TaskView');
  render(<TaskView />);
  // The section's own row: the one its label sits in, which takes the drop.
  const header = (await screen.findByText(/^Später/)).parentElement;
  expect(header).toBeTruthy();
  const payload = JSON.stringify(dropped);
  const dataTransfer = {
    types: ['application/aperio-task'],
    getData: (type: string) => (type === 'application/aperio-task' ? payload : ''),
  };
  await act(async () => {
    fireEvent.drop(header!, { dataTransfer });
  });
}
const question = () => screen.findByRole('dialog', { name: 'Ohne Uhrzeit verschieben?' });

describe('TaskView → dropping a task with a time on another list’s section', () => {
  it('asks before moving it, and moves nothing on Abbrechen', async () => {
    await dropOnLater();
    expect((await question()).textContent).toMatch(/„Exchange-Aufgaben“ speichert nur ganze Tage/);
    expect(moves()).toHaveLength(0);
    fireEvent.click(within(await question()).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Ohne Uhrzeit verschieben?' })).toBeNull(),
    );
    expect(moves()).toHaveLength(0);
  });

  it('moves it into the section without its time once the answer is yes', async () => {
    await dropOnLater();
    const yes = { name: 'Ohne Uhrzeit verschieben' };
    fireEvent.click(within(await question()).getByRole('button', yes));
    await waitFor(() => expect(moves()).toHaveLength(1));
    const { task: moved, target } = moveAsked(moves()[0][1]);
    expect(moved.id).toBe('t-1');
    expect(target).toEqual({ list_id: 'L2', section_id: 'S2', without_times: true });
  });

  it('takes its subtasks along inside its own list too, and asks nothing (S11)', async () => {
    await dropOnLater({ ...TIMED, list_id: 'L2' });
    await waitFor(() => expect(moves()).toHaveLength(1));
    const { target } = moveAsked(moves()[0][1]);
    expect(target).toEqual({ list_id: 'L2', section_id: 'S2', without_times: false });
    expect(invokeMock.mock.calls.some(([command]) => command === 'update_task')).toBe(false);
  });
});
