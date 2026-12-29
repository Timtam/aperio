import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { Task, TaskList } from '../api/types';
import { TaskDialog } from './TaskDialog';
import { WITHOUT_TIME, asksFirst, isDone, wentOut } from '../testing/taskActions';
import { storedSettings } from '../testing/settings';

/**
 * What the core asks before the editor saves: "Abbrechen" writes nothing and lands on the
 * list picker, the way to keep what would be lost.
 */

const saving = asksFirst(WITHOUT_TIME, isDone('„Arzt anrufen“ gespeichert.'));
const invokeMock = vi.hoisted(() => vi.fn<[string, unknown?], Promise<unknown>>());
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const TIMED: TaskList = {
  id: 'L1',
  name: 'Haushalt',
  read_only: false,
  task_capabilities: DEFAULT_TASK_CAPABILITIES,
} as unknown as TaskList;
/** Whole days only, as Google Tasks and Exchange keep them. */
const DAYS: TaskList = {
  id: 'L2',
  name: 'Google',
  read_only: false,
  task_capabilities: { ...DEFAULT_TASK_CAPABILITIES, task_time_of_day: false },
} as unknown as TaskList;

const STORE = {
  taskLists: [TIMED, DAYS] as TaskList[],
  selectedTaskListIds: new Set(['L1', 'L2']),
  colorLabels: [],
};

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: () => {} }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
const SHOWN = { tasks: [] };
vi.mock('../state/useTasks', () => ({ useTasks: () => SHOWN }));
vi.mock('../state/useTaskStatusToggle', () => ({
  useTaskStatusActions: () => ({ toggle: () => {}, set: () => {} }),
}));
vi.mock('../state/useTaskPriority', () => ({ useTaskPriorityAction: () => () => {} }));
vi.mock('./lastUsedTaskList', () => ({
  readLastUsedTaskList: () => null,
  writeLastUsedTaskList: () => {},
}));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});

/** A task at 10:00 on a day, in the list that keeps times. */
const TASK = {
  id: 'task-1',
  list_id: 'L1',
  title: 'Arzt anrufen',
  description: null,
  status: 'open',
  priority: 'medium',
  effort: 'medium',
  assignees: [],
  reminders: [],
  parent_id: null,
  section_id: null,
  color_label: null,
  recurrence: null,
  deadline_reminder_days: null,
  scheduled_date: '2026-12-14',
  scheduled_time: '10:00:00',
  scheduled_end_time: null,
  deadline_date: null,
  deadline_time: null,
} as unknown as Task;

const saves = () => wentOut(invokeMock.mock.calls, 'save_task').map(({ edit }) => edit);

async function openInDaysList() {
  render(
    <div id="app-root">
      <TaskDialog isOpen onClose={onClose} task={TASK} />
    </div>,
  );
  await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
  const picker = screen.getByRole('combobox', { name: /^liste$/i }) as HTMLSelectElement;
  fireEvent.change(picker, { target: { value: 'L2' } });
  fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
  const question = await screen.findByRole('dialog', { name: 'Ohne Uhrzeit?' });
  return { picker, question };
}

const onClose = vi.fn();

beforeEach(() => storedSettings({ cascadeEnabled: false, autoDate: false, autoSelfAssign: false }));
beforeEach(() => {
  invokeMock.mockImplementation(async (command, payload) => {
    if (command === 'save_task') return saving(payload);
    return command === 'task_current_user' ? null : [];
  });
});

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockReset();
  onClose.mockClear();
});

describe('TaskDialog → a save the core asks about', () => {
  it('writes nothing on Abbrechen, and lands on the list', async () => {
    const { picker, question } = await openInDaysList();
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(document.activeElement).toBe(picker));
    expect(saves()).toEqual([]);
    expect(onClose).not.toHaveBeenCalled();
  });

  it('saves once the answer is yes, without the focus going to the list', async () => {
    const { picker, question } = await openInDaysList();
    const landed = vi.fn();
    picker.addEventListener('focus', landed);
    fireEvent.click(within(question).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(landed).not.toHaveBeenCalled();
    const [{ task, edited }] = saves();
    expect([task.id, edited.list_id, edited.scheduled_time]).toEqual(['task-1', 'L2', '10:00:00']);
  });
});
