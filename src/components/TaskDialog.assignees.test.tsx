import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { Task, TaskList } from '../api/types';

// Imported up front, not inside a test: the first test would otherwise pay
// for loading the whole dialog (1-3 s alone, many times that while the
// machine is busy) inside its own time limit, and a test that timed out
// while loading went on to render into the next one.
import { TaskDialog } from './TaskDialog';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * The "Assigned to" field says what it knows (decision 130).
 *
 * The people a task can be assigned to are read from the provider whenever
 * the editor opens a list. A failed read used to be an empty list, and an
 * empty list hid the field: a Vikunja token made before 2.4 lacks the
 * permission that read needs, and every picker vanished without a word. Now
 * the field stays wherever the list can hold assignees, and says whether the
 * people are loading, could not be read — and why — or are nobody.
 */

/** The rows `useTasks` answers and the list's read finds: the family a moved
 *  task takes along. */
const TASKS = vi.hoisted(() => ({ rows: [] as unknown[] }));

const { invokeMock, members, saved } = vi.hoisted(() => {
  /** What `task_list_members` answers, one entry per call; the last repeats. */
  const members: { answers: Array<() => Promise<unknown>> } = { answers: [] };
  /** How the host answers a save, by task id: the parts a moved task's copy
   *  stands without, the list its original stayed in, the id its copy got,
   *  or the error it fails with. */
  const saved: {
    leftOut: Record<string, unknown[]>;
    keptIn: Record<string, string>;
    newId: Record<string, string>;
    fails: Record<string, unknown>;
  } = { leftOut: {}, keptIn: {}, newId: {}, fails: {} };
  let calls = 0;
  const invokeMock = vi.fn((command: string, args?: unknown) => {
    if (command === 'get_tasks') return Promise.resolve(TASKS.rows);
    // The host answers a save with the row it wrote.
    if (command === 'update_task') {
      const task = (args as { task: { id: string } }).task;
      if (task.id in saved.fails) return Promise.reject(saved.fails[task.id]);
      return Promise.resolve({
        ...task,
        ...(saved.newId[task.id] ? { id: saved.newId[task.id] } : {}),
        ...(saved.leftOut[task.id] ? { left_out: saved.leftOut[task.id] } : {}),
        ...(saved.keptIn[task.id]
          ? { original_left_in: { container: saved.keptIn[task.id], deletion: 'busy' } }
          : {}),
      });
    }
    if (command === 'task_list_members') {
      const answer = members.answers[Math.min(calls, members.answers.length - 1)];
      calls += 1;
      return answer ? answer() : Promise.resolve([]);
    }
    if (command === 'task_current_user') return Promise.resolve(null);
    return Promise.resolve([]);
  });
  const reset = () => {
    calls = 0;
  };
  return { invokeMock, members: Object.assign(members, { reset }), saved };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

/** A shared Vikunja list: it holds any number of assignees. */
const SHARED: TaskList = {
  id: 'list-shared',
  name: 'Haushalt',
  read_only: false,
  task_capabilities: { ...DEFAULT_TASK_CAPABILITIES, task_assignment: 'multiple' },
} as unknown as TaskList;
/** Another shared list, to switch to. */
const OTHER: TaskList = { ...SHARED, id: 'list-other', name: 'Arbeit' } as unknown as TaskList;
/** A local list: nobody to assign, ever. */
const LOCAL: TaskList = {
  id: 'list-local',
  name: 'Lokal',
  read_only: false,
  task_capabilities: DEFAULT_TASK_CAPABILITIES,
} as unknown as TaskList;

const STORE = {
  taskLists: [SHARED, OTHER, LOCAL],
  selectedTaskListIds: new Set(['list-shared', 'list-other', 'list-local']),
  colorLabels: [],
  sectionsByList: {} as Record<string, unknown[]>,
  sectionsWritten: {},
  sectionsReadFailure: {},
  loadSections: () => Promise.resolve(),
  needSections: () => {},
};
const VIEW_STATE = { showHiddenTaskListTargets: false, timeStepMinutes: 15 };
const CASCADE = {
  enabled: false,
  autoDate: false,
  autoSelfAssign: false,
  priorityScale: 'three',
};

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: () => {} }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/useTasks', () => ({ useTasks: () => ({ tasks: TASKS.rows }) }));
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

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  members.answers = [];
  members.reset();
  TASKS.rows = [];
  STORE.taskLists = [SHARED, OTHER, LOCAL];
  STORE.sectionsByList = {};
  saved.leftOut = {};
  saved.keptIn = {};
  saved.newId = {};
  saved.fails = {};
});

async function open(listId: string) {
  render(<TaskDialog isOpen onClose={() => {}} task={null} defaultListId={listId} />);
}

const poolReads = () =>
  invokeMock.mock.calls.filter((call) => call[0] === 'task_list_members').length;

describe('TaskDialog → "Assigned to"', () => {
  it('names the permission a refused token lacks, and reads again on request', async () => {
    members.answers = [
      () =>
        Promise.reject(coreError(Facts.readRefused('token-refused', 'users search (projects)'))),
      () => Promise.resolve([{ id: '3', name: 'bob' }]),
    ];
    await open('list-shared');

    const failure = await screen.findByText(/users search \(projects\)/);
    // The refusal's own sentence, not the general "could not be loaded" with
    // the raw message in it.
    expect(failure.textContent).toMatch(
      /API-Token des Kontos abgelehnt|refused the account's API token/,
    );
    expect(failure.textContent).not.toMatch(/token-refused/);
    const retry = screen.getByRole('button', { name: /erneut versuchen|try again/i });
    expect(retry.getAttribute('aria-describedby')).toBe(failure.id);

    // The button unmounts the moment it is pressed; focus must not fall out
    // of the field, and ends on the picker once the people arrive.
    retry.focus();
    fireEvent.click(retry);
    await waitFor(() => expect(poolReads()).toBe(2));
    await waitFor(() =>
      expect(screen.queryByText(/users search \(projects\)/)).toBeNull(),
    );
    expect(screen.queryByRole('button', { name: /erneut versuchen|try again/i })).toBeNull();
    // The select says which field it is, not only its first option.
    await waitFor(() =>
      expect(screen.getByRole('combobox', { name: /zugewiesen an|assigned to/i })).toBe(
        document.activeElement,
      ),
    );
  });

  it('never takes focus from outside the field when the list changes', async () => {
    // A click on the dialog's text blurs the field to nowhere; later, a new
    // list read must not pull focus off the list select, where arrow keys
    // would then assign a person.
    members.answers = [() => Promise.resolve([{ id: '3', name: 'bob', email: null }])];
    await open('list-shared');
    const picker = await screen.findByRole('combobox', { name: /zugewiesen an|assigned to/i });
    picker.focus();
    picker.blur();
    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
    list.focus();
    fireEvent.change(list, { target: { value: 'list-other' } });
    await waitFor(() => expect(poolReads()).toBe(2));
    await screen.findByRole('combobox', { name: /zugewiesen an|assigned to/i });
    expect(document.activeElement).toBe(list);
  });

  it("leaves the old list's people behind and saves the ones picked from the new list", async () => {
    // Toni, 2026-12-16: a task moved to a Vikunja list in the editor, with
    // people picked there in the same save, arrived without them. The editor
    // offers the new list's members, so the old list's people go when the
    // list changes, as on the phone; whom the user picks there is saved. A
    // subtask that follows leaves its people behind too.
    members.answers = [
      () => Promise.resolve([{ id: '3', name: 'bob', email: null }]),
      () => Promise.resolve([{ id: '5', name: 'carol', email: null }]),
    ];
    const task = {
      id: 't1',
      list_id: 'list-shared',
      title: 'Einkaufen',
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      assignees: [{ id: '3', name: 'bob', email: null }],
      reminders: [],
      parent_id: null,
      section_id: null,
    } as unknown as Task;
    const child = { ...task, id: 't2', title: 'Milch', parent_id: 't1' } as Task;
    TASKS.rows = [task, child];
    render(<TaskDialog isOpen onClose={() => {}} task={task} />);
    await screen.findByRole('button', { name: /bob entfernen|remove bob/i });

    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
    fireEvent.change(list, { target: { value: 'list-other' } });
    await waitFor(() => expect(poolReads()).toBe(2));
    const picker = await screen.findByRole('combobox', { name: /zugewiesen an|assigned to/i });
    await waitFor(() => expect(picker.querySelector('option[value="5"]')).not.toBeNull());
    // The new list's people are read and shown: bob, whom the form would
    // still show as a chip, is not among them.
    expect(screen.queryByRole('button', { name: /bob entfernen|remove bob/i })).toBeNull();
    fireEvent.change(picker, { target: { value: '5' } });
    await screen.findByRole('button', { name: /carol entfernen|remove carol/i });

    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));
    const saves = () =>
      invokeMock.mock.calls
        .filter(([command]) => command === 'update_task')
        .map(([, args]) => args as { task: Task; previousListId: string });
    await waitFor(() => expect(saves()).toHaveLength(2));
    const [written, followed] = saves();
    expect(written.task.list_id).toBe('list-other');
    expect(written.previousListId).toBe('list-shared');
    expect(written.task.assignees.map((a) => a.id)).toEqual(['5']);
    expect(followed.task.id).toBe('t2');
    expect(followed.task.list_id).toBe('list-other');
    expect(followed.task.assignees).toEqual([]);
  });

  /** People are read for each list: Haushalt has bob and alice, Arbeit carol. */
  const byList = () => [
    () => Promise.resolve([
      { id: '3', name: 'bob', email: null },
      { id: '4', name: 'alice', email: null },
    ]),
    () => Promise.resolve([{ id: '5', name: 'carol', email: null }]),
    () => Promise.resolve([
      { id: '3', name: 'bob', email: null },
      { id: '4', name: 'alice', email: null },
    ]),
  ];
  const chip = (name: string) =>
    screen.queryByRole('button', { name: new RegExp(`${name} entfernen|remove ${name}`, 'i') });
  /** Passes another list on the way, as an arrow key down and up does, and
   *  waits until that list's people are read before coming back. */
  async function passArbeit() {
    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
    fireEvent.change(list, { target: { value: 'list-other' } });
    const picker = await screen.findByRole('combobox', { name: /zugewiesen an|assigned to/i });
    await waitFor(() => expect(picker.querySelector('option[value="5"]')).not.toBeNull());
    expect(chip('bob')).toBeNull();
    expect(chip('alice')).toBeNull();
    fireEvent.change(list, { target: { value: 'list-shared' } });
  }

  it('gives a list it passes back whom the form held there, saved or just picked', async () => {
    // Arrow keys on the list select change the list at every step: passing
    // another list on the way must not cost the task its people, neither the
    // saved bob nor alice, picked before the list changed.
    members.answers = byList();
    const task = {
      id: 't1',
      list_id: 'list-shared',
      title: 'Einkaufen',
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      assignees: [{ id: '3', name: 'bob', email: null }],
      reminders: [],
      parent_id: null,
      section_id: null,
    } as unknown as Task;
    render(<TaskDialog isOpen onClose={() => {}} task={task} />);
    await screen.findByRole('button', { name: /bob entfernen|remove bob/i });
    const picker = screen.getByRole('combobox', { name: /zugewiesen an|assigned to/i });
    await waitFor(() => expect(picker.querySelector('option[value="4"]')).not.toBeNull());
    fireEvent.change(picker, { target: { value: '4' } });
    await screen.findByRole('button', { name: /alice entfernen|remove alice/i });

    await passArbeit();
    await screen.findByRole('button', { name: /bob entfernen|remove bob/i });
    await screen.findByRole('button', { name: /alice entfernen|remove alice/i });
  });

  it('does the same for a new task', async () => {
    members.answers = byList();
    await open('list-shared');
    const picker = await screen.findByRole('combobox', { name: /zugewiesen an|assigned to/i });
    await waitFor(() => expect(picker.querySelector('option[value="3"]')).not.toBeNull());
    fireEvent.change(picker, { target: { value: '3' } });
    await screen.findByRole('button', { name: /bob entfernen|remove bob/i });

    await passArbeit();
    await screen.findByRole('button', { name: /bob entfernen|remove bob/i });
  });

  it('gives back whom the form held when a suggestion took it away, not an older set', async () => {
    // bob was picked, kept across a pass, then removed. A title suggestion
    // moves the form to Arbeit; back on Haushalt through the list field, the
    // form holds nobody — as when the suggestion took it away.
    const S = byList()[0];
    const O = byList()[1];
    members.answers = [S, O, S, O, S];
    const offer = {
      id: 'earlier',
      list_id: 'list-other',
      title: 'Einkaufen',
      description: null,
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      assignees: [],
      reminders: [],
      recurrence: null,
      color_label: null,
      deadline_reminder_days: null,
      parent_id: null,
      section_id: null,
    } as unknown as Task;
    const dialog = (prefillFrom: Task | null) => (
      <TaskDialog
        isOpen
        onClose={() => {}}
        task={null}
        defaultListId="list-shared"
        prefillFrom={prefillFrom}
      />
    );
    const view = render(dialog(null));
    const picker = await screen.findByRole('combobox', { name: /zugewiesen an|assigned to/i });
    await waitFor(() => expect(picker.querySelector('option[value="3"]')).not.toBeNull());
    fireEvent.change(picker, { target: { value: '3' } });
    await passArbeit();
    fireEvent.click(await screen.findByRole('button', { name: /bob entfernen|remove bob/i }));
    await waitFor(() => expect(chip('bob')).toBeNull());

    view.rerender(dialog(offer));
    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i }) as HTMLSelectElement;
    await waitFor(() => expect(list.value).toBe('list-other'));
    await waitFor(() => expect(poolReads()).toBe(4));
    fireEvent.change(list, { target: { value: 'list-shared' } });
    await waitFor(() => expect(poolReads()).toBe(5));
    const back = await screen.findByRole('combobox', { name: /zugewiesen an|assigned to/i });
    await waitFor(() => expect(back.querySelector('option[value="3"]')).not.toBeNull());
    expect(chip('bob')).toBeNull();
  });

  it('keeps what the form held on a list it left through a catalog refresh', async () => {
    // Back on its baseline, the form reads as untouched, and a background
    // refresh of the list catalog resets it. The people picked on Arbeit
    // before coming back still return there.
    members.answers = [...byList(), byList()[1]];
    const task = {
      id: 't1',
      list_id: 'list-shared',
      title: 'Einkaufen',
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      assignees: [{ id: '3', name: 'bob', email: null }],
      reminders: [],
      parent_id: null,
      section_id: null,
    } as unknown as Task;
    const dialog = () => <TaskDialog isOpen onClose={() => {}} task={task} />;
    const view = render(dialog());
    await screen.findByRole('button', { name: /bob entfernen|remove bob/i });
    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
    fireEvent.change(list, { target: { value: 'list-other' } });
    const picker = await screen.findByRole('combobox', { name: /zugewiesen an|assigned to/i });
    await waitFor(() => expect(picker.querySelector('option[value="5"]')).not.toBeNull());
    fireEvent.change(picker, { target: { value: '5' } });
    await screen.findByRole('button', { name: /carol entfernen|remove carol/i });
    fireEvent.change(list, { target: { value: 'list-shared' } });
    await screen.findByRole('button', { name: /bob entfernen|remove bob/i });

    STORE.taskLists = [...STORE.taskLists];
    view.rerender(dialog());
    fireEvent.change(list, { target: { value: 'list-other' } });
    await screen.findByRole('button', { name: /carol entfernen|remove carol/i });
  });

  it('says any other failure too, with what the host said', async () => {
    members.answers = [() => Promise.reject({ code: 'network', message: 'offline' })];
    await open('list-shared');
    await screen.findByText(/konnten nicht geladen werden: network: offline|could not be loaded: network: offline/);
  });

  it('says so when nobody on the list can be assigned', async () => {
    members.answers = [() => Promise.resolve([])];
    await open('list-shared');
    await screen.findByText(/niemanden zum Zuweisen|Nobody on this list/);
  });

  it('asks who you are as a dialog you opened, which asks even a waiting account', async () => {
    // G14: what you open asks; a view's lookup waits (stage 1b-1b-5a).
    await open('list-shared');
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith('task_current_user', {
        listId: 'list-shared',
        opened: true,
      }),
    );
  });

  it('shows no field where the list cannot hold assignees at all', async () => {
    await open('list-local');
    await waitFor(() => expect(poolReads()).toBe(1));
    expect(screen.queryByText(/^Zugewiesen an$|^Assigned to$/)).toBeNull();
  });
});

describe('TaskDialog → moving to another list', () => {
  /** Haushalt and Arbeit, both with sections. */
  const withSections = (list: TaskList) =>
    ({
      ...list,
      task_capabilities: { ...list.task_capabilities, sections: true },
    }) as unknown as TaskList;

  it('files the task and its subtasks in the section picked there, and says what the copy is without', async () => {
    // Toni, 2026-12-16: a move dropped the section picked in the new list,
    // and a copy that stood without its people kept the original. Now the
    // picked section goes with the task and the subtasks that follow it, and
    // a copy short of a part finishes the move and says so.
    STORE.taskLists = [withSections(SHARED), withSections(OTHER), LOCAL];
    STORE.sectionsByList = {
      'list-shared': [{ id: 's1', list_id: 'list-shared', name: 'Wochenende' }],
      'list-other': [{ id: 's9', list_id: 'list-other', name: 'Diese Woche' }],
    };
    saved.leftOut = {
      t1: [{ part: 'assignees', cause: Facts.busy() }],
    };
    // Each copy at the target gets an id of its own.
    saved.newId = { t1: 'n1', t2: 'n2' };
    const task = {
      id: 't1',
      list_id: 'list-shared',
      title: 'Einkaufen',
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      assignees: [],
      reminders: [],
      parent_id: null,
      section_id: 's1',
    } as unknown as Task;
    const child = { ...task, id: 't2', title: 'Milch', parent_id: 't1' } as Task;
    const grandchild = { ...task, id: 't3', title: 'Hafermilch', parent_id: 't2' } as Task;
    TASKS.rows = [task, child, grandchild];
    render(<TaskDialog isOpen onClose={() => {}} task={task} />);

    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
    fireEvent.change(list, { target: { value: 'list-other' } });
    const section = screen.getByRole('combobox', { name: /^abschnitt$|^section$/i });
    await waitFor(() => expect(section.querySelector('option[value="s9"]')).not.toBeNull());
    fireEvent.change(section, { target: { value: 's9' } });

    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));
    const saves = () =>
      invokeMock.mock.calls
        .filter(([command]) => command === 'update_task')
        .map(([, args]) => args as { task: Task });
    await waitFor(() => expect(saves()).toHaveLength(3));
    const [written, followed, below] = saves();
    expect(written.task.list_id).toBe('list-other');
    expect(written.task.section_id).toBe('s9');
    expect(followed.task.id).toBe('t2');
    expect(followed.task.section_id).toBe('s9');
    // Under its parent's copy, not the original that goes; a grandchild
    // under its own parent's copy.
    expect(followed.task.parent_id).toBe('n1');
    expect(below.task.id).toBe('t3');
    expect(below.task.parent_id).toBe('n2');
    await screen.findByText(/„Einkaufen“ wurde verschoben, aber ohne die Personen|"Einkaufen" was moved, but without its people/);
  });

  it('says the kept original and what the copy lacks when a subtask fails after it', async () => {
    // B14 (round 5 of #128, round 1 of #308): the task moved, a busy provider
    // kept its original and turned its people away, and then a subtask
    // failed. The rows that came back used to be lost with the failure.
    saved.newId = { t1: 'n1' };
    saved.keptIn = { t1: 'list-shared' };
    saved.leftOut = {
      t1: [{ part: 'assignees', cause: Facts.busy() }],
    };
    saved.fails = { t2: coreError(Facts.busy()) };
    const task = {
      id: 't1',
      list_id: 'list-shared',
      title: 'Einkaufen',
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      assignees: [],
      reminders: [],
      parent_id: null,
      section_id: null,
    } as unknown as Task;
    const child = { ...task, id: 't2', title: 'Milch', parent_id: 't1' } as Task;
    TASKS.rows = [task, child];
    render(<TaskDialog isOpen onClose={() => {}} task={task} />);

    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
    fireEvent.change(list, { target: { value: 'list-other' } });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));

    const notice = await screen.findByText(/außerdem ohne die Personen|also without its people/);
    const said = notice.textContent ?? '';
    // The original still holds the subtask that did not go: never "delete it".
    expect(said).toMatch(/Verschiebe es nicht noch einmal|Do not move it again/);
    expect(said).not.toMatch(/Lösche es dort selbst|Delete it there yourself/);
    expect(said).toMatch(/Die Kopie steht außerdem ohne die Personen|The copy is also without its people/);
    // The busy provider is said once, with the subtask that did not go and
    // what to do about it, not as a second "only partly saved" (TODO B14).
    expect(said).toMatch(/ohne die Unteraufgabe „Milch“|without its subtask "Milch"/);
    expect(said.match(/ausgelastet|busy/g)).toHaveLength(1);
    expect(said).not.toMatch(/nur zum Teil gespeichert|only partly saved/);
    expect(said).toMatch(/Öffne später „Einkaufen“ in „Arbeit“|Later, open "Einkaufen" in "Arbeit"/);
  });

  it('names every subtask of the family that did not go after a busy stop', async () => {
    // The editor moves the whole family: a stop at the child leaves the
    // grandchild behind too, and both are named.
    saved.newId = { t1: 'n1' };
    saved.keptIn = { t1: 'list-shared' };
    saved.fails = { t2: coreError(Facts.busy()) };
    const task = {
      id: 't1',
      list_id: 'list-shared',
      title: 'Einkaufen',
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      assignees: [],
      reminders: [],
      parent_id: null,
      section_id: null,
    } as unknown as Task;
    const child = { ...task, id: 't2', title: 'Milch', parent_id: 't1' } as Task;
    const grandchild = { ...task, id: 't3', title: 'Hafermilch', parent_id: 't2' } as Task;
    TASKS.rows = [task, child, grandchild];
    render(<TaskDialog isOpen onClose={() => {}} task={task} />);

    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
    fireEvent.change(list, { target: { value: 'list-other' } });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));

    const notice = await screen.findByText(
      /ohne die Unteraufgaben „Milch“ und „Hafermilch“|without its subtasks "Milch" and "Hafermilch"/,
    );
    expect(notice.textContent).toMatch(
      /Die fehlenden Unteraufgaben stehen noch unter dem Original von „Einkaufen“|The missing subtasks are still under the original of "Einkaufen"/,
    );
  });

  it('names only the subtasks after the one that went', async () => {
    saved.newId = { t1: 'n1', t2: 'n2' };
    saved.keptIn = { t1: 'list-shared' };
    saved.fails = { t3: coreError(Facts.busy()) };
    const task = {
      id: 't1',
      list_id: 'list-shared',
      title: 'Einkaufen',
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      assignees: [],
      reminders: [],
      parent_id: null,
      section_id: null,
    } as unknown as Task;
    const milch = { ...task, id: 't2', title: 'Milch', parent_id: 't1' } as Task;
    const brot = { ...task, id: 't3', title: 'Brot', parent_id: 't1' } as Task;
    TASKS.rows = [task, milch, brot];
    render(<TaskDialog isOpen onClose={() => {}} task={task} />);

    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
    fireEvent.change(list, { target: { value: 'list-other' } });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));

    const notice = await screen.findByText(/ohne die Unteraufgabe „Brot“|without its subtask "Brot"/);
    expect(notice.textContent).not.toMatch(/Milch/);
  });

  it.each([
    ['in_progress', false, false],
    ['in_progress', true, false],
    ['completed', false, false],
    ['completed', true, true],
  ] as const)(
    'says the subtasks missed the new status only when they had one to take (%s, coupling %s)',
    async (status, coupling, said) => {
      // Review round 2: a moved task is a root, and only a completed or
      // cancelled status with coupling on passes down to its subtasks.
      CASCADE.enabled = coupling;
      try {
        saved.newId = { t1: 'n1' };
        saved.fails = { t2: coreError(Facts.busy()) };
        const task = {
          id: 't1',
          list_id: 'list-shared',
          title: 'Einkaufen',
          status: 'open',
          priority: 'medium',
          effort: 'medium',
          assignees: [],
          reminders: [],
          parent_id: null,
          section_id: null,
        } as unknown as Task;
        const child = { ...task, id: 't2', title: 'Milch', parent_id: 't1' } as Task;
        TASKS.rows = [task, child];
        render(<TaskDialog isOpen onClose={() => {}} task={task} />);

        fireEvent.change(screen.getByRole('combobox', { name: /^status$/i }), {
          target: { value: status },
        });
        const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
        fireEvent.change(list, { target: { value: 'list-other' } });
        fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));

        const notice = await screen.findByText(
          /ohne die Unteraufgabe „Milch“|without its subtask "Milch"/,
        );
        expect(/neuen Status|new status/.test(notice.textContent ?? '')).toBe(said);
      } finally {
        CASCADE.enabled = false;
      }
    },
  );

  it('keeps the plain sentence when a subtask still to go lost its parent already', async () => {
    // Review round 1: the family goes as Milch, Brot, Hafermilch; a stop at
    // Brot leaves Hafermilch, whose parent Milch went already. It is not
    // under the original of „Einkaufen“, and adding it under the moved task
    // would put it at the wrong place.
    saved.newId = { t1: 'n1', t2: 'n2' };
    saved.keptIn = { t1: 'list-shared' };
    saved.fails = { t3: coreError(Facts.busy()) };
    const task = {
      id: 't1',
      list_id: 'list-shared',
      title: 'Einkaufen',
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      assignees: [],
      reminders: [],
      parent_id: null,
      section_id: null,
    } as unknown as Task;
    const milch = { ...task, id: 't2', title: 'Milch', parent_id: 't1' } as Task;
    const brot = { ...task, id: 't3', title: 'Brot', parent_id: 't1' } as Task;
    const hafer = { ...task, id: 't4', title: 'Hafermilch', parent_id: 't2' } as Task;
    TASKS.rows = [task, milch, brot, hafer];
    render(<TaskDialog isOpen onClose={() => {}} task={task} />);

    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
    fireEvent.change(list, { target: { value: 'list-other' } });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));

    const notice = await screen.findByText(/Original in „Gemeinsam“|original in "Gemeinsam"|ließ sich nicht entfernen|could not be removed/);
    expect(notice.textContent).not.toMatch(/stehen noch unter dem Original|still under the original/);
    expect(notice.textContent).not.toMatch(/unter „Unteraufgaben“|under "Subtasks"/);
  });

  it('closes when a subtask fails for another reason after the task moved, saying why', async () => {
    // Toni, 2026-12-16: the task moved, then a subtask was turned away for
    // another reason than a busy provider. The editor used to stay open,
    // and saving again made a second copy. Now it closes into a sentence
    // that says what is missing and why, in words.
    saved.newId = { t1: 'n1' };
    saved.fails = { t2: { code: 'auth', message: 'Vikunja HTTP 403' } };
    const task = {
      id: 't1',
      list_id: 'list-shared',
      title: 'Einkaufen',
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      assignees: [],
      reminders: [],
      parent_id: null,
      section_id: null,
    } as unknown as Task;
    const child = { ...task, id: 't2', title: 'Milch', parent_id: 't1' } as Task;
    TASKS.rows = [task, child];
    render(<TaskDialog isOpen onClose={() => {}} task={task} />);

    const list = screen.getByRole('combobox', { name: /^liste$|^list$/i });
    fireEvent.change(list, { target: { value: 'list-other' } });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));

    const notice = await screen.findByText(
      /Sie brach bei den übrigen Unteraufgaben ab|it stopped at the remaining subtasks/,
    );
    expect(notice.textContent).toMatch(
      /Grund: der Anbieter hat den Zugang abgelehnt \(Vikunja HTTP 403\)|Reason: the provider refused access \(Vikunja HTTP 403\)/,
    );
    expect(notice.textContent).not.toMatch(/auth:/);
    // The form is gone: nothing offers to save the move a second time.
    expect(screen.queryByRole('button', { name: /^speichern$|^save$/i })).toBeNull();
  });
});
