import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared/testing/capabilities';

import type { Task, TaskList } from '../api/types';

// Imported up front, not inside a test: the first test would otherwise pay
// for loading the whole dialog (1-3 s alone, many times that while the
// machine is busy) inside its own time limit, and a test that timed out
// while loading went on to render into the next one.
import { TaskDialog } from './TaskDialog';
import { aTask } from '@aperio/shared/testing/items';
import { SURE, askedFor, asksFirst, done, isDone, wentOut } from '@aperio/shared/testing/taskActions';
import { storedSettings } from '../testing/settings';

/**
 * What the task editor does with the answers of the core: it closes, it stays open to try
 * again, it can only be closed where saving again would write twice what stands already
 * (decision 273), or it goes on with the task it created and the subtasks still missing.
 */

const { invokeMock, answers, resetAnswers } = vi.hoisted(() => {
  /** What each command answers, by name: called in order, the last repeats. */
  const answers: Record<string, Array<(args: unknown) => Promise<unknown>>> = {};
  const calls: Record<string, number> = {};
  const invokeMock = vi.fn((command: string, args: unknown) => {
    const list = answers[command];
    if (!list || list.length === 0) {
      return Promise.resolve(command === 'task_current_user' ? null : []);
    }
    const n = calls[command] ?? 0;
    calls[command] = n + 1;
    return list[Math.min(n, list.length - 1)](args);
  });
  const resetAnswers = () => {
    for (const key of Object.keys(answers)) delete answers[key];
    for (const key of Object.keys(calls)) delete calls[key];
  };
  return { invokeMock, answers, resetAnswers };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const LIST: TaskList = {
  id: 'L1',
  name: 'Haushalt',
  read_only: false,
  task_capabilities: DEFAULT_TASK_CAPABILITIES,
} as unknown as TaskList;

/** A list that keeps no subtasks, for the drafts guard. */
const FLAT_LIST: TaskList = {
  id: 'L2',
  name: 'Flach',
  read_only: false,
  task_capabilities: { ...DEFAULT_TASK_CAPABILITIES, subtasks: false },
} as unknown as TaskList;

const STORE = {
  taskLists: [LIST] as TaskList[],
  selectedTaskListIds: new Set(['L1']),
  colorLabels: [],
};
const invalidateData = vi.fn();
const announce = vi.fn();
const TASKS: { current: Task[] } = { current: [] };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useTasks', () => ({ useTasks: () => ({ tasks: TASKS.current }) }));
vi.mock('../state/useTaskStatusToggle', () => ({
  useTaskStatusActions: () => ({ toggle: () => {}, set: () => {} }),
}));
vi.mock('../state/useTaskPriority', () => ({ useTaskPriorityAction: () => () => {} }));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});

beforeEach(() => storedSettings({ cascadeEnabled: false, autoDate: false, autoSelfAssign: false }));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  invalidateData.mockClear();
  announce.mockClear();
  TASKS.current = [];
  STORE.taskLists = [LIST];
  STORE.selectedTaskListIds = new Set(['L1']);
  resetAnswers();
});

const created = (id: string, title: string): Task => aTask({ id, list_id: 'L1', title });

async function openNew(onClose = () => {}) {
  render(<TaskDialog isOpen onClose={onClose} task={null} defaultListId="L1" />);
  fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
    target: { value: 'Einkaufen' },
  });
}

const typeSubtask = (title: string) =>
  fireEvent.change(screen.getByLabelText('Titel der neuen Unteraufgabe'), {
    target: { value: title },
  });

function addDraft(title: string) {
  typeSubtask(title);
  fireEvent.click(screen.getByRole('button', { name: 'Hinzufügen' }));
}

const create = () => fireEvent.click(screen.getByRole('button', { name: 'Anlegen' }));

const saves = () => wentOut(invokeMock.mock.calls, 'save_task').map((asked) => asked.save);

/** "Einkaufen" stands as `task`, and the subtasks `missing` are still to be created. */
const standsWithout =
  (task: Task, ...missing: string[]) =>
  () =>
    Promise.resolve(
      isDone('Nicht jede Unteraufgabe wurde angelegt.', {
        stands: 'partly',
        task,
        to_create: missing,
      }),
    );

describe('TaskDialog → a save', () => {
  it('stays open where nothing was saved, and says why', async () => {
    answers.save_task = [
      () => Promise.resolve(isDone('Das ging nicht.', { stands: 'nothing' })),
    ];
    const onClose = vi.fn();
    await openNew(onClose);
    create();
    expect((await screen.findByRole('alert')).textContent).toBe('Das ging nicht.');
    expect(screen.getByRole('button', { name: 'Anlegen' })).toBeEnabled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('can only be closed where it stands in part', async () => {
    answers.save_task = [
      () => Promise.resolve(isDone('Nur zum Teil gespeichert.', { stands: 'partly' })),
    ];
    const onClose = vi.fn();
    render(<TaskDialog isOpen onClose={onClose} task={created('t-1', 'Umzug')} />);
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    const note = await screen.findByText('Nur zum Teil gespeichert.');
    // Focused, so it is read out.
    await waitFor(() => expect(document.activeElement).toBe(note));
    expect(screen.queryByRole('button', { name: 'Speichern' })).toBeNull();
    expect(invalidateData).toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Schließen' }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(saves()).toHaveLength(1);
  });

  it('says whether you chose the status yourself', async () => {
    answers.save_task = [() => Promise.resolve(isDone('Gespeichert.'))];
    const onClose = vi.fn();
    render(<TaskDialog isOpen onClose={onClose} task={created('t-1', 'Umzug')} />);
    fireEvent.change(screen.getByRole('combobox', { name: 'Status' }), {
      target: { value: 'completed' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(saves().map(({ form }) => [form.status_chosen, form.status])).toEqual([[true, 'completed']]);
    expect(announce.mock.calls).toEqual([['Gespeichert.']]);
  });

  it('goes on with the created task and the subtasks that are missing', async () => {
    // Stored with a day its create derived (started → pinned to today).
    const task = { ...created('t-1', 'Einkaufen'), scheduled_date: '2026-10-24' } as Task;
    answers.save_task = [
      standsWithout(task, 'Brot'),
      () => Promise.resolve(isDone('Gespeichert.')),
    ];
    const onClose = vi.fn();
    await openNew(onClose);
    addDraft('Milch');
    addDraft('Brot');
    create();
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toBe('Nicht jede Unteraufgabe wurde angelegt.');
    expect(onClose).not.toHaveBeenCalled();
    expect(invalidateData).toHaveBeenCalled();
    // The editor edits the task that stands; the draft that was made is
    // gone, the one that was not stays, under a heading of its own.
    expect(screen.getByRole('button', { name: 'Speichern' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Anlegen' })).toBeNull();
    expect(screen.queryByText('Milch')).toBeNull();
    expect(screen.getByRole('list', { name: 'Noch nicht angelegte Unteraufgaben' })).toBeTruthy();
    expect(screen.getByText('Brot')).toBeTruthy();

    // A change to the task after that is saved, not dropped.
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Einkaufen Samstag' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    // The task was not created again: only the draft left goes, under it.
    const [first, { task: was, form, subtasks }] = saves();
    expect([first.task, first.form.title, first.subtasks]).toEqual([
      null,
      'Einkaufen',
      ['Milch', 'Brot'],
    ]);
    expect([was, form.title, subtasks]).toEqual([task, 'Einkaufen Samstag', ['Brot']]);
    // The day the create stored is kept, though you never typed it.
    expect(form.planned.day).toBe('2026-10-24');
  });

  it('goes on under the copy where the created task was moved meanwhile (#309)', async () => {
    const OTHER: TaskList = { ...LIST, id: 'L3', name: 'Garten' } as unknown as TaskList;
    STORE.taskLists = [LIST, OTHER];
    STORE.selectedTaskListIds = new Set(['L1', 'L3']);
    answers.save_task = [
      standsWithout(created('t-1', 'Einkaufen'), 'Brot'),
      standsWithout(created('t-9', 'Einkaufen'), 'Brot'),
    ];
    await openNew();
    addDraft('Brot');
    create();
    await screen.findByRole('button', { name: 'Speichern' });
    fireEvent.change(screen.getByRole('combobox', { name: /^liste$/i }), {
      target: { value: 'L3' },
    });
    for (const count of [2, 3]) {
      fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
      await waitFor(() => expect(saves()).toHaveLength(count));
      await waitFor(() => expect(screen.getByRole('button', { name: 'Speichern' })).toBeEnabled());
    }
    // Never under the original, which may be left behind.
    expect(saves().map(({ task, subtasks }) => [task?.id, subtasks])).toEqual([
      [undefined, ['Brot']],
      ['t-1', ['Brot']],
      ['t-9', ['Brot']],
    ]);
  });

  it('goes on with an edited task as it was saved, where its new subtask is missing', async () => {
    const OTHER: TaskList = { ...LIST, id: 'L3', name: 'Garten' } as unknown as TaskList;
    STORE.taskLists = [LIST, OTHER];
    STORE.selectedTaskListIds = new Set(['L1', 'L3']);
    const moved = { ...created('t-9', 'Umzug'), list_id: 'L3' } as Task;
    answers.save_task = [
      standsWithout(moved, 'Brot'),
      () => Promise.resolve(isDone('Gespeichert.')),
    ];
    const onClose = vi.fn();
    render(<TaskDialog isOpen onClose={onClose} task={created('t-1', 'Umzug')} />);
    fireEvent.change(screen.getByRole('combobox', { name: /^liste$/i }), {
      target: { value: 'L3' },
    });
    typeSubtask('Brot');
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    await screen.findByRole('alert');
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    // Not from where it was opened: there it is gone.
    expect(saves().map(({ task, form, subtasks }) => [task?.id, form.list_id, subtasks])).toEqual([
      ['t-1', 'L3', ['Brot']],
      ['t-9', 'L3', ['Brot']],
    ]);
  });

  it('adds none while it saves: the editor closes then, and it would be gone', async () => {
    let end = () => {};
    const refused = isDone('Das ging nicht.', { stands: 'nothing' });
    answers.save_task = [() => new Promise((resolve) => (end = () => resolve(refused)))];
    await openNew();
    addDraft('Brot');
    create();
    announce.mockClear();
    addDraft('Milch');
    expect(screen.queryByText('Milch')).toBeNull();
    expect(announce).not.toHaveBeenCalled();
    end();
    await screen.findByRole('alert');
    expect(screen.getByLabelText('Titel der neuen Unteraufgabe')).toHaveValue('Milch');
    fireEvent.click(screen.getByRole('button', { name: 'Hinzufügen' }));
    expect(screen.getByText('Milch')).toBeTruthy();
  });

  it('takes along a subtask that is typed and was not added, once', async () => {
    answers.save_task = [
      () => Promise.resolve(isDone('Das ging nicht.', { stands: 'nothing' })),
      () => Promise.resolve(isDone('Gespeichert.')),
    ];
    render(<TaskDialog isOpen onClose={() => {}} task={created('t-1', 'Umzug')} />);
    const typed = screen.getByLabelText('Titel der neuen Unteraufgabe');
    fireEvent.change(typed, { target: { value: ' Brot ' } });
    const saving = () => fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    saving();
    // Nothing is left there to add while it is saved.
    expect(typed).toHaveValue('');
    await screen.findByRole('alert');
    // It was not made, and can be seen.
    const left = screen.getByRole('list', { name: 'Noch nicht angelegte Unteraufgaben' });
    expect(left).toHaveTextContent('Brot');
    saving();
    await waitFor(() => expect(saves()).toHaveLength(2));
    expect(saves().map(({ subtasks }) => subtasks)).toEqual([['Brot'], ['Brot']]);
  });

  it('says so where the drafts left would go to a list without subtasks', async () => {
    STORE.taskLists = [LIST, FLAT_LIST];
    STORE.selectedTaskListIds = new Set(['L1', 'L2']);
    answers.save_task = [standsWithout(created('t-1', 'Einkaufen'), 'Brot')];
    await openNew();
    addDraft('Brot');
    create();
    await screen.findByRole('button', { name: 'Speichern' });
    fireEvent.change(screen.getByRole('combobox', { name: /^liste$/i }), {
      target: { value: 'L2' },
    });
    expect(screen.getByText(/unterstützt keine Unteraufgaben/)).toBeTruthy();
  });
});

describe('TaskDialog → a deletion', () => {
  const openAndDelete = async (onClose = vi.fn()) => {
    answers.delete_task = [(args) => Promise.resolve(asksFirst(SURE, isDone('Gelöscht.'))(args))];
    render(<TaskDialog isOpen onClose={onClose} task={created('t-1', 'Umzug')} />);
    fireEvent.click(screen.getByRole('button', { name: 'Löschen' }));
    const question = within(await screen.findByRole('dialog', { name: 'Aufgabe löschen' }));
    return { onClose, press: (name: string) => fireEvent.click(question.getByRole('button', { name })) };
  };
  const deletions = () => wentOut(invokeMock.mock.calls, 'delete_task');

  it('asks, and closes the editor once the task is gone', async () => {
    const { onClose, press } = await openAndDelete();
    press('Bestätigen');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(deletions().map(({ deletion }) => deletion.task.id)).toEqual(['t-1']);
    expect(announce.mock.calls).toEqual([['Gelöscht.']]);
  });

  it('leaves the editor as it is on Abbrechen', async () => {
    const { onClose, press } = await openAndDelete();
    press('Abbrechen');
    await waitFor(() => expect(screen.getByRole('button', { name: 'Speichern' })).toBeEnabled());
    expect(deletions()).toEqual([]);
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe('TaskDialog → a subtask added to a task that stands', () => {
  const field = () => screen.getByLabelText('Titel der neuen Unteraufgabe') as HTMLInputElement;

  it('is said, the field empties and the rows are read again', async () => {
    // Also where it stands without all that belongs to it: adding it again would make two.
    for (const stands of ['whole', 'partly'] as const) {
      announce.mockClear();
      invalidateData.mockClear();
      answers.create_subtask = [() => Promise.resolve(done('„Milch“ hinzugefügt.', { stands }))];
      const { unmount } = render(
        <TaskDialog isOpen onClose={() => {}} task={created('p1', 'Einkaufen')} />,
      );
      addDraft('Milch');
      await waitFor(() => expect(announce.mock.calls).toEqual([['„Milch“ hinzugefügt.']]));
      await waitFor(() => expect(field().value).toBe(''));
      expect(invalidateData).toHaveBeenCalled();
      unmount();
    }
    const asked = invokeMock.mock.calls.filter(([command]) => command === 'create_subtask');
    expect(asked.map(([, args]) => askedFor(args).subtask)).toEqual([
      expect.objectContaining({ parent: created('p1', 'Einkaufen'), title: 'Milch' }),
      expect.objectContaining({ parent: created('p1', 'Einkaufen'), title: 'Milch' }),
    ]);
  });

  it('keeps its title where it was not added', async () => {
    answers.create_subtask = [
      () => Promise.resolve(done('Das ging nicht.', { stands: 'nothing' })),
    ];
    render(<TaskDialog isOpen onClose={() => {}} task={created('p1', 'Einkaufen')} />);
    addDraft('Milch');
    await waitFor(() => expect(announce.mock.calls).toEqual([['Das ging nicht.']]));
    expect(field().value).toBe('Milch');
  });
});

describe('TaskDialog → closed without saving', () => {
  const press = (name: string) => fireEvent.click(screen.getByRole('button', { name }));
  const asked = () => screen.findByRole('dialog', { name: 'Änderungen verwerfen?' });

  it('goes at once where nothing was typed, whatever it was handed', () => {
    const onClose = vi.fn();
    const more = { defaultTitle: 'Einkaufen', prefillFrom: created('t-0', 'Einkaufen') };
    render(<TaskDialog isOpen onClose={onClose} task={null} defaultListId="L1" {...more} />);
    press('Abbrechen');
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('follows its subtasks without a question', async () => {
    const onClose = vi.fn();
    const task = created('p1', 'Umzug');
    TASKS.current = [{ ...task, status: 'completed' }];
    render(<TaskDialog isOpen onClose={onClose} task={task} />);
    await waitFor(() => expect(screen.getByLabelText('Status')).toHaveValue('completed'));
    press('Abbrechen');
    expect(onClose).toHaveBeenCalledTimes(1);

    // Open again is what it was opened with, and not what is stored by now.
    fireEvent.change(screen.getByLabelText('Status'), { target: { value: 'open' } });
    press('Abbrechen');
    await asked();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('asks for a day whose year was typed with two digits', async () => {
    render(<TaskDialog isOpen onClose={() => {}} task={created('p1', 'Umzug')} />);
    const day = document.querySelector<HTMLInputElement>('input[type="date"]')!;
    fireEvent.change(day, { target: { value: '0027-12-31' } });
    fireEvent.keyDown(day, { key: 'Escape' });
    await asked();
    expect(day.value).toBe('2027-12-31');
  });

  it('asks for a subtask that is staged', async () => {
    const onClose = vi.fn();
    render(<TaskDialog isOpen onClose={onClose} task={null} defaultListId="L1" />);
    addDraft('Milch');
    press('Abbrechen');
    await asked();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('asks where something was typed', async () => {
    const onClose = vi.fn();
    await openNew(onClose);
    press('Abbrechen');
    await asked();
    press('Weiter bearbeiten');
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Verwerfen' })).toBeNull());
    expect(onClose).not.toHaveBeenCalled();
    press('Dialog schließen');
    await asked();
    press('Verwerfen');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it('asks for a subtask that is typed and not added', async () => {
    render(<TaskDialog isOpen onClose={() => {}} task={created('p1', 'Umzug')} />);
    fireEvent.change(screen.getByLabelText('Titel der neuen Unteraufgabe'), {
      target: { value: 'Milch' },
    });
    press('Abbrechen');
    await asked();
  });
});
