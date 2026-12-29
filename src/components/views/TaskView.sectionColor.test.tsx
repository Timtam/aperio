import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { Task, TaskList } from '../../api/types';
import { stored } from '../../testing/settingsHost';
import { sectionSaved } from '../../testing/taskActions';

/** A section's colour is stored by the host; what then stands shows, and is said. */

const invokeMock = vi.hoisted(() =>
  vi.fn((command: string): Promise<unknown> =>
    Promise.resolve(command === 'show_context_menu' ? 'color:red' : null),
  ),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
const announce = vi.hoisted(() => vi.fn());
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));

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
  colorLabels: [{ id: 'red', name: 'Rot', hex: '#ff0000', ad_hoc: false }],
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
  stored.sections = { L1: [SECTION] };
});
afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  announce.mockClear();
  localStorage.removeItem('aperio.tasks.groupBy');
});

describe('TaskView → a section colour', () => {
  it('shows on its tasks once it is stored', async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === 'save_section') {
        const coloured = { ...SECTION, color_label: 'red' };
        stored.sections = { L1: [coloured] };
        return Promise.resolve(sectionSaved(coloured, 'Farbe von „Später“: Rot.'));
      }
      return Promise.resolve(command === 'show_context_menu' ? 'color:red' : null);
    });
    const { TaskView } = await import('./TaskView');
    const { container } = render(<TaskView />);
    fireEvent.click(await screen.findByRole('button', { name: /Später/ }));
    await waitFor(() => expect(announce).toHaveBeenCalledTimes(1));
    const section = { list_id: 'L1', before: SECTION, name: 'Später', colour: 'red' };
    expect(invokeMock).toHaveBeenCalledWith('save_section', { section });
    expect(announce.mock.calls[0][0]).toContain('Rot');
    expect(container.innerHTML).toMatch(/#ff0000|rgb\(255, 0, 0\)/);
  });
});
