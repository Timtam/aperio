import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { Task, TaskList } from '../../api/types';
import { stored } from '../../testing/settingsHost';
import { WITHOUT_TIME, asksFirst, isDone, wentOut } from '../../testing/taskActions';

/**
 * A task dropped on a section of another list, or of its own: it goes there with its
 * subtasks, and what the core asks before is asked.
 */

const invokeMock = vi.hoisted(() => vi.fn<[string, unknown?], Promise<unknown>>());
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
};
vi.mock('../../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));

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
beforeEach(() => {
  stored.sections = { L2: [{ id: 'S2', list_id: 'L2', name: 'Später', color_label: null, order: 0 }] };
});
afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockReset();
  localStorage.removeItem('aperio.tasks.groupBy');
});

const moves = () => wentOut(invokeMock.mock.calls, 'move_family');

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
const question = () => screen.findByRole('dialog', { name: 'Ohne Uhrzeit?' });
const answering = (answer: (payload: unknown) => unknown) =>
  invokeMock.mockImplementation(async (command, payload) =>
    command === 'move_family' ? answer(payload) : null,
  );

describe('TaskView → dropping a task on a section', () => {
  it('asks first, and moves nothing on Abbrechen', async () => {
    answering(asksFirst(WITHOUT_TIME, isDone('Verschoben.')));
    await dropOnLater();
    fireEvent.click(within(await question()).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Ohne Uhrzeit?' })).toBeNull());
    expect(moves()).toEqual([]);
  });

  it('moves it into the section once the answer is yes', async () => {
    answering(asksFirst(WITHOUT_TIME, isDone('Verschoben.')));
    await dropOnLater();
    fireEvent.click(within(await question()).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(moves()).toHaveLength(1));
    const [{ family }] = moves();
    expect([family.task.id, family.target]).toEqual(['t-1', { list_id: 'L2', section_id: 'S2' }]);
  });

  it('moves it with its subtasks inside its own list too (S11)', async () => {
    answering(() => isDone('Verschoben.'));
    await dropOnLater({ ...TIMED, list_id: 'L2' });
    await waitFor(() => expect(moves()).toHaveLength(1));
    expect(moves()[0].family.target).toEqual({ list_id: 'L2', section_id: 'S2' });
    expect(invokeMock.mock.calls.some(([command]) => command === 'update_task')).toBe(false);
  });
});
