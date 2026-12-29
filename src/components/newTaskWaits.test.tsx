import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { Task, TaskList } from '../api/types';
import { QuickAddTaskDialog } from './QuickAddTaskDialog';
import { TaskDialog } from './TaskDialog';
import { askedFor, done } from '../testing/taskActions';
import { storedSettings } from '../testing/settings';

/**
 * A new task whose provider cannot take it now (stage 7 of the pending
 * changes): the quick add lets it wait and says so. It goes by a name of Aperio's
 * own until it stands, and an editor open on it goes on with the task it became.
 */

const OWN = 'aperio-new-1';

const { invokeMock, tasks, announce } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  tasks: { current: [] as unknown[] },
  announce: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const LIST = {
  id: 'L1',
  name: 'Haushalt',
  account_id: 'A',
  read_only: false,
  task_capabilities: DEFAULT_TASK_CAPABILITIES,
} as unknown as TaskList;
const STORE = {
  taskLists: [LIST],
  selectedTaskListIds: new Set(['L1']),
  colorLabels: [],
};
const invalidateData = () => {};

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData, openTaskDialog: () => {} }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useTasks', () => ({ useTasks: () => ({ tasks: tasks.current }) }));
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

const task = (id: string, title: string, more: Partial<Task> = {}): Task =>
  ({
    id,
    list_id: 'L1',
    title,
    status: 'open',
    priority: 'medium',
    effort: 'medium',
    assignees: [],
    reminders: [],
    parent_id: null,
    section_id: null,
    ...more,
  }) as unknown as Task;

/** Google does not answer: what may wait is kept, under a name of Aperio's own. */
function offline() {
  invokeMock.mockImplementation(async (command: string, args?: unknown) => {
    switch (command) {
      case 'create_task': {
        const { title } = (args as { task: { title: string } }).task;
        return task(OWN, title, { was: OWN, pending: 'not_sent' });
      }
      case 'create_subtask':
        return done(`„${askedFor(args).subtask.title}“ hinzugefügt.`);
      case 'task_current_user':
        return null;
      default:
        return [];
    }
  });
}

beforeEach(() => storedSettings({ cascadeEnabled: false, autoDate: false, autoSelfAssign: false }));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockReset();
  announce.mockClear();
  tasks.current = [];
});

const titled = (title: string) =>
  fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
    target: { value: title },
  });

function subtask(title: string) {
  fireEvent.change(screen.getByLabelText('Titel der neuen Unteraufgabe'), {
    target: { value: title },
  });
  fireEvent.click(screen.getByRole('button', { name: 'Hinzufügen' }));
}

describe('a new task that waits', () => {
  it('is kept and said by the quick add', async () => {
    offline();
    const onClose = vi.fn();
    render(<QuickAddTaskDialog isOpen onClose={onClose} />);
    titled('Einkaufen');
    fireEvent.submit(screen.getByRole('combobox', { name: /^titel$/i }).closest('form')!);
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(announce.mock.calls).toEqual([['Aufgabe „Einkaufen" wurde angelegt. Wartet.']]);
  });
});

describe('an editor open on a task that waited', () => {
  it('goes on with the task it became', async () => {
    offline();
    const waits = task(OWN, 'Einkaufen', { was: OWN, pending: 'not_sent' });
    const milk = (parent_id: string) => task('m', 'Milch', { parent_id });
    tasks.current = [waits, milk(OWN)];
    const dialog = () => <TaskDialog isOpen onClose={() => {}} task={waits} />;
    const view = render(dialog());
    const rows = () => within(screen.getByRole('listbox', { name: /unteraufgaben/i }));
    expect(rows().getAllByRole('option')).toHaveLength(1);
    // No sound is kept by a name that will not last.
    expect(screen.queryByRole('group', { name: 'Benachrichtigungston' })).toBeNull();
    titled('Großeinkauf');

    tasks.current = [task('t9', 'Einkaufen', { was: OWN }), milk('t9')];
    view.rerender(dialog());
    expect(rows().getAllByRole('option')).toHaveLength(1);
    const title = screen.getByRole('combobox', { name: /^titel$/i }) as HTMLInputElement;
    expect(title.value).toBe('Großeinkauf');
    expect(screen.getByRole('group', { name: 'Benachrichtigungston' })).toBeTruthy();
    // What is added under it hangs on the task that stands.
    subtask('Brot');
    const asked = () => invokeMock.mock.calls.filter(([command]) => command === 'create_subtask');
    await waitFor(() => expect(asked()).toHaveLength(1));
    expect(askedFor(asked()[0][1]).subtask.parent.id).toBe('t9');
  });
});
