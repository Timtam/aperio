import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { Task, TaskList } from '../api/types';
import { TaskDialog } from './TaskDialog';

/**
 * A task with a time saved into a list that keeps whole days only: the time
 * would be dropped by the server without an error. The editor asks first;
 * "Ohne Uhrzeit speichern" writes it without one, "Abbrechen" writes nothing
 * and lands on the list picker (Toni, 2026-11-30: "Uhrzeit der Aufgabe").
 */

const invokeMock = vi.hoisted(() =>
  vi.fn((command: string, args?: unknown) => {
    if (command === 'update_task') {
      return Promise.resolve((args as { task: Record<string, unknown> }).task);
    }
    return Promise.resolve(command === 'task_current_user' ? null : []);
  }),
);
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
  sectionsByList: {},
  sectionsWritten: {},
  sectionsReadFailure: {},
  loadSections: () => Promise.resolve(),
};
const VIEW_STATE = { showHiddenTaskListTargets: false, timeStepMinutes: 15 };
const CASCADE = { enabled: false, autoDate: false, autoSelfAssign: false, priorityScale: 'three' };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: () => {} }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/useTasks', () => ({ useTasks: () => ({ tasks: [] }) }));
vi.mock('../state/useTaskStatusToggle', () => ({
  useTaskStatusActions: () => ({ toggle: () => {}, set: () => {} }),
}));
vi.mock('../state/useTaskPriority', () => ({ useTaskPriorityAction: () => () => {} }));
vi.mock('../state/taskCascadeContext', () => ({ useTaskCascadeEnabled: () => CASCADE }));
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

const updates = () => invokeMock.mock.calls.filter((c) => c[0] === 'update_task');

async function openInDaysList() {
  render(
    <div id="app-root">
      <TaskDialog isOpen onClose={() => {}} task={TASK} />
    </div>,
  );
  await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
  const picker = screen.getByRole('combobox', { name: /^liste$/i }) as HTMLSelectElement;
  fireEvent.change(picker, { target: { value: 'L2' } });
  fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
  const question = await screen.findByRole('dialog', { name: 'Ohne Uhrzeit speichern?' });
  return { picker, question };
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
});

describe('TaskDialog → a time into a list that keeps whole days', () => {
  it('asks before saving, writes nothing on Abbrechen, and lands on the list', async () => {
    const { picker, question } = await openInDaysList();
    expect(question.textContent).toMatch(/„Google“ speichert nur ganze Tage/);
    expect(updates()).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(document.activeElement).toBe(picker));
    expect(updates()).toHaveLength(0);
  });

  it('saves without the time once the answer is yes', async () => {
    const { picker, question } = await openInDaysList();
    fireEvent.click(within(question).getByRole('button', { name: 'Ohne Uhrzeit speichern' }));
    await waitFor(() => expect(updates()).toHaveLength(1));
    // Yes does not send the focus to the list: that is the way back after No.
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(document.activeElement).not.toBe(picker);
    const sent = (updates()[0][1] as { task: Record<string, unknown> }).task;
    expect(sent.scheduled_date).toBe('2026-12-14');
    expect(sent.scheduled_time).toBeNull();
  });
});
