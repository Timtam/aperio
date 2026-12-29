import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES, hostTold } from '@aperio/shared';

import type { Task, TaskList } from '../api/types';
import { CalendarStoreProvider } from '../state/CalendarStore';
import { Facts, coreError } from '../testing/coreErrors';
import { stored } from '../testing/settingsHost';
import { creationAsked, taskStands } from '../testing/taskEdit';
import { storedSettings } from '../testing/settings';

/**
 * The task editor's inline section writes against the real store (decision
 * 277). A section made on a list whose sections could not be read is offered
 * and selected all the same: the picker says where the task is filed, as the
 * save sends it. A section write's failure is said at its field, and the next
 * one that works takes it away.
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
  task_capabilities: { ...DEFAULT_TASK_CAPABILITIES, sections: true, manageable_sections: true },
} as unknown as TaskList;

/** A second list, to move to. */
const OTHER = { ...LIST, id: 'L2', name: 'Arbeit' } as TaskList;

const announce = vi.fn();

vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: () => {} }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useTasks', () => ({ useTasks: () => ({ tasks: [] }) }));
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

const BUSY = coreError(Facts.busy());
const SAID_BUSY =
  'Der Anbieter ist gerade ausgelastet. Es wurde nichts geändert. Versuche es später noch einmal.';
const EINKAUF = { id: 's1', list_id: 'L1', name: 'Einkauf', position: 0, color_label: null };
/** The section is made, and its list has it. */
const made = () => {
  stored.sections = { L1: [EINKAUF] };
  return Promise.resolve(EINKAUF);
};
/** A local write's failure: a section's colour never reaches a provider. */
const LOCKED = { code: 'internal', message: 'database is locked' };

const aTask = {
  id: 't1',
  list_id: 'L1',
  title: 'Milch',
  status: 'open',
  priority: 'medium',
  effort: 'medium',
  assignees: [],
  reminders: [],
  parent_id: null,
};

beforeEach(() => storedSettings({ cascadeEnabled: false, autoDate: false, autoSelfAssign: false }));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  announce.mockClear();
  resetAnswers();
});

async function openNew() {
  answers.list_task_lists = [() => Promise.resolve([LIST])];
  const { TaskDialog } = await import('./TaskDialog');
  render(
    <CalendarStoreProvider>
      <TaskDialog isOpen onClose={() => {}} task={null} defaultListId="L1" />
    </CalendarStoreProvider>,
  );
  return (await screen.findByLabelText('Abschnitt')) as HTMLSelectElement;
}

async function addSection(name: string) {
  fireEvent.click(screen.getByRole('button', { name: '+ Abschnitt' }));
  const box = screen.getByLabelText('Name des neuen Abschnitts');
  fireEvent.change(box, { target: { value: name } });
  const editor = box.parentElement as HTMLElement;
  fireEvent.click(within(editor).getByRole('button', { name: 'Anlegen' }));
}

describe('TaskDialog → a section written where none could be read', () => {
  it('offers and selects the new section when every read of the list failed', async () => {
    // Todoist turns the first read away and the one after the create too:
    // the create landed, so the picker shows "Einkauf", as the save sends it.
    stored.unread = { L1: BUSY };
    answers.create_section = [made];
    const picker = await openNew();
    await addSection('Einkauf');
    await waitFor(() => expect(picker.value).toBe('s1'));
    expect(picker.selectedOptions[0]?.textContent).toBe('Einkauf');
    expect(announce).toHaveBeenCalledWith('Abschnitt „Einkauf" wurde angelegt.');
  });

  it("says the sections could not be read, and keeps the task's own section", async () => {
    // A task filed in "Einkauf", its list's sections turned away: the picker
    // must not read "No section" while the save keeps the section.
    answers.list_task_lists = [() => Promise.resolve([LIST, OTHER])];
    stored.unread = { L1: BUSY };
    // Another server gives a section of its own the same id.
    stored.sections = { L2: [{ ...EINKAUF, list_id: 'L2', name: 'Büro' }] };
    const task = { ...aTask, section_id: 's1' } as unknown as Task;
    const { TaskDialog } = await import('./TaskDialog');
    render(
      <CalendarStoreProvider>
        <TaskDialog isOpen onClose={() => {}} task={task} />
      </CalendarStoreProvider>,
    );
    const picker = (await screen.findByLabelText('Abschnitt')) as HTMLSelectElement;
    await waitFor(() =>
      expect(picker).toHaveAccessibleDescription(
        'Die Abschnitte dieser Liste konnten nicht geladen werden: der Anbieter ist gerade ' +
          'ausgelastet. Versuche es später noch einmal.',
      ),
    );
    expect(picker.value).toBe('s1');
    expect(picker.selectedOptions[0]?.textContent).toBe('Bisheriger Abschnitt (nicht geladen)');
    // Its name is not known: it is neither renamed nor deleted from here.
    const field = within(picker.closest('.form__field') as HTMLElement);
    expect(field.getByRole('button', { name: '+ Abschnitt' })).toBeTruthy();
    expect(field.queryByRole('button', { name: 'Umbenennen' })).toBeNull();
    expect(field.queryByRole('button', { name: 'Löschen' })).toBeNull();
    // In another list it is no place at all.
    const lists = screen.getByLabelText('Liste') as HTMLSelectElement;
    await waitFor(() => expect(lists.querySelector('option[value="L2"]')).not.toBeNull());
    fireEvent.change(lists, { target: { value: 'L2' } });
    expect(await screen.findByRole('option', { name: 'Büro' })).toBeTruthy();
    expect(picker.value).toBe('');
    expect(screen.queryByText('Bisheriger Abschnitt (nicht geladen)')).toBeNull();
    // Back in its own, which never had it as far as was seen, it is one again.
    fireEvent.change(lists, { target: { value: 'L1' } });
    expect(await screen.findByText('Bisheriger Abschnitt (nicht geladen)')).toBeTruthy();
  });

  it('keeps the section of a task that its list does not have yet, until it goes away', async () => {
    // Filed on another device: the task was read since, the sections were not.
    answers.list_task_lists = [() => Promise.resolve([LIST])];
    const BAD = { ...EINKAUF, id: 's0', name: 'Bad' };
    stored.sections = { L1: [BAD] };
    const task = { ...aTask, section_id: 's1' } as unknown as Task;
    const { TaskDialog } = await import('./TaskDialog');
    render(
      <CalendarStoreProvider>
        <TaskDialog isOpen onClose={() => {}} task={task} />
      </CalendarStoreProvider>,
    );
    const picker = (await screen.findByLabelText('Abschnitt')) as HTMLSelectElement;
    await waitFor(() => expect(picker.querySelector('option[value="s0"]')).not.toBeNull());
    expect(picker.value).toBe('s1');
    expect(picker.selectedOptions[0]?.textContent).toBe('Bisheriger Abschnitt (nicht geladen)');

    const read = async (...sections: (typeof EINKAUF)[]) => {
      stored.sections = { L1: sections };
      const of = { scope: 'sections', account_id: '', container_id: 'L1' } as const;
      await act(async () => hostTold({ kind: 'cache_updated', of }));
    };
    await read(BAD, EINKAUF);
    await waitFor(() => expect(picker.selectedOptions[0]?.textContent).toBe('Einkauf'));
    await read(BAD);
    await waitFor(() => expect(picker.value).toBe(''));
    // It is offered no more, neither here nor where another is picked meanwhile.
    expect(picker.querySelector('option[value="s1"]')).toBeNull();
    await read(BAD, EINKAUF);
    fireEvent.change(picker, { target: { value: 's0' } });
    await read(BAD);
    await waitFor(() => expect(picker.querySelector('option[value="s1"]')).toBeNull());
    expect(picker.value).toBe('s0');
  });

  it('carries no section to another list, even one whose sections could not be read', async () => {
    // "Einkauf" was picked in "Haushalt"; the list then changes to one whose
    // sections are turned away. The old section is no place in it.
    answers.list_task_lists = [() => Promise.resolve([LIST, OTHER])];
    stored.sections = { L1: [EINKAUF] };
    stored.unread = { L2: BUSY };
    const { TaskDialog } = await import('./TaskDialog');
    render(
      <CalendarStoreProvider>
        <TaskDialog isOpen onClose={() => {}} task={null} defaultListId="L1" />
      </CalendarStoreProvider>,
    );
    const picker = (await screen.findByLabelText('Abschnitt')) as HTMLSelectElement;
    await waitFor(() => expect(picker.querySelector('option[value="s1"]')).not.toBeNull());
    fireEvent.change(picker, { target: { value: 's1' } });
    const lists = screen.getByLabelText('Liste') as HTMLSelectElement;
    await waitFor(() => expect(lists.querySelector('option[value="L2"]')).not.toBeNull());
    fireEvent.change(lists, { target: { value: 'L2' } });
    await waitFor(() => expect(picker).toHaveAccessibleDescription(/nicht geladen werden/));
    expect(picker.value).toBe('');
    expect(screen.queryByText('Bisheriger Abschnitt (nicht geladen)')).toBeNull();
    // And the save sends what the picker says: no section.
    answers.create_task_with_subtasks = [
      (args) => Promise.resolve(taskStands({ ...creationAsked(args).task, id: 't9' } as Task)),
    ];
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Milch' },
    });
    const dialogForm = within(picker.closest('form') as HTMLElement);
    fireEvent.click(dialogForm.getAllByRole('button', { name: 'Anlegen' }).at(-1) as HTMLElement);
    const asked = () =>
      invokeMock.mock.calls.filter(([cmd]) => cmd === 'create_task_with_subtasks');
    await waitFor(() => expect(asked()).toHaveLength(1));
    const { list_id, task } = creationAsked(asked()[0][1]);
    expect([list_id, task.section_id]).toEqual(['L2', null]);
  });

  it('takes a section failure away once the next try lands', async () => {
    answers.create_section = [() => Promise.reject(BUSY), made];
    const picker = await openNew();
    await addSection('Einkauf');
    expect((await screen.findByRole('alert')).textContent).toBe(SAID_BUSY);
    const editor = screen.getByLabelText('Name des neuen Abschnitts').parentElement as HTMLElement;
    fireEvent.click(within(editor).getByRole('button', { name: 'Anlegen' }));
    await waitFor(() => expect(picker.value).toBe('s1'));
    expect(screen.queryByText(SAID_BUSY)).toBeNull();
  });

  it('never says "nothing was changed" when the colour fails after the section landed', async () => {
    // The section stands; only its colour — a local write, no provider's —
    // did not follow. "Nothing was changed" would be false, and creating it
    // again would make two.
    answers.list_color_labels = [
      () => Promise.resolve([{ id: 'red', name: 'Rot', color: '#ff0000', position: 0 }]),
    ];
    answers.create_section = [made];
    answers.set_section_color = [() => Promise.reject(LOCKED)];
    const picker = await openNew();
    fireEvent.click(screen.getByRole('button', { name: '+ Abschnitt' }));
    fireEvent.change(screen.getByLabelText('Name des neuen Abschnitts'), {
      target: { value: 'Einkauf' },
    });
    const color = (await screen.findByLabelText('Abschnittsfarbe')) as HTMLSelectElement;
    await waitFor(() => expect(color.querySelector('option[value="red"]')).not.toBeNull());
    fireEvent.change(color, { target: { value: 'red' } });
    const editor = screen.getByLabelText('Name des neuen Abschnitts').parentElement as HTMLElement;
    fireEvent.click(within(editor).getByRole('button', { name: 'Anlegen' }));
    await waitFor(() => expect(picker.value).toBe('s1'));
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Die Änderung ist nur zum Teil gespeichert: Sie brach beim Speichern der Farbe ab. Grund: in ' +
        'Aperio ist ein Fehler aufgetreten (database is locked). Prüfe, was angekommen ist.',
    );
    expect(screen.queryByLabelText('Name des neuen Abschnitts')).toBeNull();
  });
});
