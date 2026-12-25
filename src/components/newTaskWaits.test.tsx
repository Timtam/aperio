import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { Task, TaskList } from '../api/types';
import { duplicateTaskAndSay } from './duplicateActions';
import { QuickAddTaskDialog } from './QuickAddTaskDialog';
import { TaskDialog } from './TaskDialog';
import { creationAsked, taskStands } from '../testing/taskEdit';
import { taskCopied } from '../testing/taskFamily';
import { subtaskAsked, subtaskStands } from '../testing/taskStatus';

/**
 * A new task whose provider cannot take it now (stage 7 of the pending
 * changes): every surface that creates one lets it wait and says so. It goes by
 * a name of Aperio's own until it stands, and an editor open on it goes on with
 * the task it became.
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
  sectionsByList: {},
  sectionsWritten: {},
  sectionsReadFailure: {},
  loadSections: () => Promise.resolve(),
  needSections: () => {},
};
const VIEW_STATE = { showHiddenTaskListTargets: false, timeStepMinutes: 15 };
const CASCADE = { enabled: false, autoDate: false, autoSelfAssign: false, priorityScale: 'three' };
const invalidateData = () => {};

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData, openTaskDialog: () => {} }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useTasks', () => ({ useTasks: () => ({ tasks: tasks.current }) }));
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
  let made = 0;
  const changes: unknown[] = [];
  /** `title` kept, under the next name. */
  const kept = (title: string, parent_id: string | null = null) => {
    made += 1;
    const id = `aperio-new-${made}`;
    changes.push({
      id: `op-${made}`,
      account_id: 'A',
      list_id: 'L1',
      item_id: id,
      state: 'waiting',
    });
    return task(id, title, { parent_id, was: id, pending: 'not_sent' });
  };
  invokeMock.mockImplementation((command: string, args?: unknown) => {
    switch (command) {
      case 'create_task': {
        const { request, mayWait } = args as { request: { title: string }; mayWait?: boolean };
        if (!mayWait) return Promise.reject({ code: 'network', message: 'offline' });
        return Promise.resolve(kept(request.title));
      }
      case 'create_task_with_subtasks': {
        const asked = creationAsked(args);
        const root = kept(asked.task.title);
        const subtasks = asked.subtasks.map((title) => kept(title, root.id));
        return Promise.resolve(taskStands(root, { subtasks }));
      }
      case 'create_subtask': {
        const { parent, title } = subtaskAsked(args);
        return Promise.resolve(subtaskStands(task('t10', title, { parent_id: parent.id })));
      }
      case 'copy_task': {
        const id = 'aperio-new-copy';
        changes.push({ id: 'op-c', account_id: 'A', list_id: 'L1', item_id: id, state: 'waiting' });
        const { rows } = taskCopied(args, id);
        const copy = { ...rows[0].task, was: id, pending: 'not_sent' };
        return Promise.resolve({ rows: [{ ...rows[0], task: copy }], stopped: null });
      }
      case 'pending_changes':
        return Promise.resolve({ accounts: [], changes });
      case 'list_accounts':
        return Promise.resolve([{ id: 'A', display_name: 'Google' }]);
      case 'task_current_user':
        return Promise.resolve(null);
      default:
        return Promise.resolve([]);
    }
  });
}

const KEPT = 'Auf diesem Gerät gespeichert. Aperio schickt es an Google, sobald Google antwortet.';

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
    expect(announce.mock.calls).toEqual([[`Aufgabe „Einkaufen" wurde angelegt. ${KEPT}`]]);
  });

  it('is kept and said by the editor, with the subtasks staged on it', async () => {
    offline();
    const onClose = vi.fn();
    render(<TaskDialog isOpen onClose={onClose} task={null} defaultListId="L1" />);
    titled('Einkaufen');
    subtask('Milch');
    subtask('Brot');
    announce.mockClear();
    fireEvent.click(screen.getByRole('button', { name: 'Anlegen' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    const asked = invokeMock.mock.calls
      .filter(([command]) => command === 'create_task_with_subtasks')
      .map(([, args]) => creationAsked(args));
    expect(asked.map((c) => [c.list_id, c.task.title, c.subtasks])).toEqual([
      ['L1', 'Einkaufen', ['Milch', 'Brot']],
    ]);
    expect(announce.mock.calls).toEqual([
      [
        'Aufgabe „Einkaufen" wurde angelegt. 3 Änderungen sind bisher nur auf diesem Gerät ' +
          'gespeichert. Aperio schickt sie weiter, sobald Google antwortet.',
      ],
    ]);
  });

  it('is kept and said where one is copied', async () => {
    offline();
    const { default: i18n } = await import('i18next');
    await duplicateTaskAndSay(task('t1', 'Einkaufen'), { announce, invalidateData, t: i18n.t });
    expect(announce.mock.calls).toEqual([[`„Einkaufen" wurde dupliziert. ${KEPT}`]]);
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
    expect(subtaskAsked(asked()[0][1]).parent.id).toBe('t9');
  });
});
