import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { Task, TaskList } from '../../api/types';

/**
 * A section's colour stays on this device, so the read after it is no
 * write's read: it waits like any other and asks no provider a wait holds
 * (G1, review round 1 of #345). What was chosen shows anyway (277).
 */

const { invokeMock, loadSections } = vi.hoisted(() => ({
  invokeMock: vi.fn((command: string) =>
    command === 'show_context_menu' ? Promise.resolve('color:red') : Promise.resolve(null),
  ),
  loadSections: vi.fn(() => Promise.resolve([])),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));

const LIST = {
  id: 'L1',
  name: 'Arbeit',
  account_id: 'acc-todoist',
  task_capabilities: DEFAULT_TASK_CAPABILITIES,
} as unknown as TaskList;
const SECTION = { id: 'S1', list_id: 'L1', name: 'Später', color_label: null, order: 0 };
const TASK = {
  id: 't-1',
  list_id: 'L1',
  parent_id: null,
  title: 'Bericht',
  description: null,
  status: 'open',
  priority: 'medium',
  section_id: 'S1',
  color_label: null,
  reminders: [],
  assignees: [],
  scheduled_date: null,
  scheduled_time: null,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
} as unknown as Task;
const TASKS = [TASK];
const LISTS = new Map([[LIST.id, LIST]]);
vi.mock('../../state/useTasks', () => ({
  useTasks: () => ({ tasks: TASKS, taskListById: LISTS, loading: false }),
}));
const STORE = {
  taskLists: [LIST],
  colorLabels: [{ id: 'red', name: 'Rot', ad_hoc: false }],
  sectionsByList: { L1: [SECTION] },
  loadSections,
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
  loadSections.mockClear();
  localStorage.removeItem('aperio.tasks.groupBy');
});

describe('TaskView → a section colour', () => {
  it('reads the sections again as a read that waits, with the colour laid over', async () => {
    const { TaskView } = await import('./TaskView');
    render(<TaskView />);
    const menu = await screen.findByRole('button', { name: /Später/ });
    fireEvent.click(menu);
    await waitFor(() => expect(loadSections).toHaveBeenCalledTimes(1));
    expect(invokeMock.mock.calls.filter(([command]) => command === 'set_section_color'))
      .toHaveLength(1);
    expect(loadSections.mock.calls[0]).toEqual([
      'L1',
      { upsert: { ...SECTION, color_label: 'red' }, local: true },
    ]);
  });
});
