import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { hostTold } from '@aperio/shared';

import type { TaskList } from '../api/types';
import { CalendarStoreProvider } from '../state/CalendarStore';
import { Facts, coreError } from '@aperio/shared/testing/coreErrors';
import { aTask } from '@aperio/shared/testing/items';
import { stored } from '@aperio/shared/testing/settingsHost';
import { asksFirst, isDone, sectionSaved, SURE, wentOut } from '@aperio/shared/testing/taskActions';
import { storedSettings } from '../testing/settings';
import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared/testing/capabilities';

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
  account_id: 'acc-todoist',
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
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});

const BUSY = coreError(Facts.busy());
const SAID_BUSY =
  'Der Anbieter ist gerade ausgelastet. Es wurde nichts geändert. Versuche es später noch einmal.';
const EINKAUF = { id: 's1', list_id: 'L1', name: 'Einkauf', order: 0, color_label: null };
/** The section is made, and its list has it. */
const made = () => {
  stored.sections = { L1: [EINKAUF] };
  return Promise.resolve(sectionSaved(EINKAUF, 'Abschnitt „Einkauf“ wurde angelegt.'));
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
    answers.save_section = [made];
    const picker = await openNew();
    await addSection('Einkauf');
    await waitFor(() => expect(picker.value).toBe('s1'));
    expect(picker.selectedOptions[0]?.textContent).toBe('Einkauf');
    expect(announce).toHaveBeenCalledWith('Abschnitt „Einkauf“ wurde angelegt.');
  });

  it("says the sections could not be read, and keeps the task's own section", async () => {
    // A task filed in "Einkauf", its list's sections turned away: the picker
    // must not read "No section" while the save keeps the section.
    answers.list_task_lists = [() => Promise.resolve([LIST, OTHER])];
    stored.unread = { L1: BUSY };
    // Another server gives a section of its own the same id.
    stored.sections = { L2: [{ ...EINKAUF, list_id: 'L2', name: 'Büro' }] };
    const task = aTask({ list_id: 'L1', section_id: 's1' });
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
    const task = aTask({ list_id: 'L1', section_id: 's1' });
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
    answers.save_task = [() => Promise.resolve(isDone('„Milch“ hinzugefügt.'))];
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Milch' },
    });
    const dialogForm = within(picker.closest('form') as HTMLElement);
    fireEvent.click(dialogForm.getAllByRole('button', { name: 'Anlegen' }).at(-1) as HTMLElement);
    const created = () => wentOut(invokeMock.mock.calls, 'save_task');
    await waitFor(() => expect(created()).toHaveLength(1));
    const [{ form }] = created().map(({ save }) => save);
    expect([form.list_id, form.section_id]).toEqual(['L2', null]);
  });

  it('takes a section failure away once the next try lands', async () => {
    answers.save_section = [() => Promise.reject(BUSY), made];
    const picker = await openNew();
    await addSection('Einkauf');
    expect((await screen.findByRole('alert')).textContent).toBe(SAID_BUSY);
    const editor = screen.getByLabelText('Name des neuen Abschnitts').parentElement as HTMLElement;
    fireEvent.click(within(editor).getByRole('button', { name: 'Anlegen' }));
    await waitFor(() => expect(picker.value).toBe('s1'));
    expect(screen.queryByText(SAID_BUSY)).toBeNull();
  });

  it('shows what came of only the half of it, and does not make it twice', async () => {
    const half = 'Die Farbe wurde nicht gespeichert.';
    stored.sections = { L1: [EINKAUF] };
    answers.save_section = [() => Promise.resolve(sectionSaved(EINKAUF, half, 'partly'))];
    const picker = await openNew();
    await addSection('Einkauf');
    await waitFor(() => expect(picker.value).toBe('s1'));
    expect((await screen.findByRole('alert')).textContent).toBe(half);
    expect(screen.queryByLabelText('Name des neuen Abschnitts')).toBeNull();
  });

  it('is not closed over the name of a section that was not made', async () => {
    await openNew();
    fireEvent.click(screen.getByRole('button', { name: 'Neuer Abschnitt' }));
    const cancel = () => fireEvent.click(screen.getAllByRole('button', { name: 'Abbrechen' }).at(-1)!);
    fireEvent.change(screen.getByLabelText('Name des neuen Abschnitts'), {
      target: { value: 'Einkauf' },
    });
    cancel();
    expect(await screen.findByRole('dialog', { name: 'Änderungen verwerfen?' })).toBeTruthy();
  });

  it('asks before a section goes, and keeps it where the answer is no', async () => {
    stored.sections = { L1: [EINKAUF] };
    const deleted = asksFirst(SURE, isDone('Abschnitt „Einkauf“ wurde gelöscht.'));
    answers.delete_section = [(asked) => Promise.resolve(deleted(asked))];
    const picker = await openNew();
    await waitFor(() => expect(picker.querySelector('option[value="s1"]')).not.toBeNull());
    fireEvent.change(picker, { target: { value: 's1' } });
    const field = within(picker.closest('.form__field') as HTMLElement);
    const press = async (name: string) => {
      fireEvent.click(field.getByRole('button', { name: 'Löschen' }));
      const question = await screen.findByRole('dialog', { name: 'Aufgabe löschen' });
      fireEvent.click(within(question).getByRole('button', { name }));
    };
    await press('Abbrechen');
    await waitFor(() => expect(screen.queryByText('Wirklich löschen?')).toBeNull());
    expect(picker.value).toBe('s1');
    expect(wentOut(invokeMock.mock.calls, 'delete_section')).toEqual([]);

    await press('Bestätigen');
    await waitFor(() => expect(picker.value).toBe(''));
    expect(wentOut(invokeMock.mock.calls, 'delete_section')).toHaveLength(1);
    expect(announce).toHaveBeenCalledWith('Abschnitt „Einkauf“ wurde gelöscht.');
    await waitFor(() => expect(document.activeElement).toBe(picker));
  });
});
