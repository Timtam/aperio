import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';
import type { TaskSaved } from '@aperio/shared';

import type { Task, TaskList } from '../api/types';

// Imported up front, not inside a test: the first test would otherwise pay
// for loading the whole dialog (1-3 s alone, many times that while the
// machine is busy) inside its own time limit, and a test that timed out
// while loading went on to render into the next one.
import { TaskDialog } from './TaskDialog';
import { Facts, coreError } from '../testing/coreErrors';
import {
  creationAsked,
  editAsked,
  editSaved,
  subtasksStopped,
  taskStands,
} from '../testing/taskEdit';
import { written } from '../testing/taskStatus';

/**
 * What the task editor says when a save fails (decision 273).
 *
 * A Tauri command rejects with a plain `{code, message}` object, and the
 * editor used to show it as `code: message` — a busy provider read out as
 * "forbidden: provider-busy: http-429", in English, in a German editor. Now a
 * refusal and a leftover read as their sentences, and a save that landed in
 * part only closes: saving again would write twice what already stands.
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
  sectionsByList: {},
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
const invalidateData = vi.fn();
const announce = vi.fn();
const TASKS: { current: Task[] } = { current: [] };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useTasks', () => ({ useTasks: () => ({ tasks: TASKS.current }) }));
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

beforeEach(() => {
  // The family is read from the task's own list.
  answers.get_tasks = [async () => TASKS.current];
});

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

const created = (id: string, title: string, parent: string | null = null): Task =>
  ({
    id,
    list_id: 'L1',
    title,
    status: 'open',
    priority: 'medium',
    effort: 'medium',
    assignees: [],
    reminders: [],
    parent_id: parent,
    section_id: null,
  }) as unknown as Task;

async function openNew(onClose = () => {}) {
  render(<TaskDialog isOpen onClose={onClose} task={null} defaultListId="L1" />);
  fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
    target: { value: 'Einkaufen' },
  });
}

function addDraft(title: string) {
  fireEvent.change(screen.getByLabelText('Titel der neuen Unteraufgabe'), {
    target: { value: title },
  });
  fireEvent.click(screen.getByRole('button', { name: 'Hinzufügen' }));
}

const create = () => fireEvent.click(screen.getByRole('button', { name: 'Anlegen' }));

const asked = (command: string) =>
  invokeMock.mock.calls.filter((call) => call[0] === command).map((call) => call[1]);
const creations = () => asked('create_task_with_subtasks').map(creationAsked);
const edits = () => asked('save_task').map(editAsked);

/** "Einkaufen" stands, and the subtasks staged with it stopped at `failure`. */
const createdButNot =
  (failure: Parameters<typeof subtasksStopped>[0], ...missing: string[]) =>
  () =>
    Promise.resolve(
      taskStands(created('t-1', 'Einkaufen'), subtasksStopped(failure, ...missing)),
    );

describe('TaskDialog → a save that failed', () => {
  it('says a busy provider in words, never its token', async () => {
    answers.create_task_with_subtasks = [() => Promise.reject(coreError(Facts.busy()))];
    await openNew();
    create();
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toBe(
      'Der Anbieter ist gerade ausgelastet. Es wurde nichts geändert. Versuche es später noch einmal.',
    );
  });

  it('keeps what the host said for anything else', async () => {
    answers.create_task_with_subtasks = [
      () => Promise.reject({ code: 'network', message: 'timed out' }),
    ];
    await openNew();
    create();
    expect((await screen.findByRole('alert')).textContent).toBe('network: timed out');
  });

  it('only closes once the task stands without one of its steps', async () => {
    answers.create_task_with_subtasks = [
      () => Promise.reject(coreError(Facts.partlySaved('assignees', Facts.busy()))),
    ];
    const onClose = vi.fn();
    await openNew(onClose);
    addDraft('Milch');
    create();
    const note = await screen.findByText(/nur zum Teil gespeichert/);
    // Focused, so it is read out; the staged subtask was never made, and is
    // named so it is not lost without a word.
    await waitFor(() => expect(document.activeElement).toBe(note));
    expect(note.textContent).toContain('Die Unteraufgabe „Milch“ wurde nicht angelegt.');
    expect(screen.queryByRole('button', { name: 'Anlegen' })).toBeNull();
    expect(invalidateData).toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Schließen' }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(creations()).toHaveLength(1);
  });

  it('names a draft that stands in part by itself, then the drafts not sent after it', async () => {
    // Vikunja: the draft is made, its parent link is turned away busy.
    answers.create_task_with_subtasks = [
      createdButNot(Facts.partlySaved('parent', Facts.busy()), 'Milch', 'Brot'),
    ];
    await openNew(vi.fn());
    addDraft('Milch');
    addDraft('Brot');
    create();
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toBe(
      '„Einkaufen“ wurde angelegt, die Unteraufgabe „Milch“ aber nur zum Teil, weil der Anbieter gerade ausgelastet ist; prüfe sie. Die Unteraufgabe „Brot“ wurde danach nicht mehr angelegt. Du bearbeitest jetzt die angelegte Aufgabe; Speichern legt die Unteraufgabe mit an. Versuche es später noch einmal.',
    );
    expect(creations().map((c) => c.subtasks)).toEqual([['Milch', 'Brot']]);
    // The draft that stands is gone from the drafts; the one not sent stays.
    expect(screen.queryByText('Milch')).toBeNull();
    expect(screen.getByText('Brot')).toBeTruthy();
  });

  it('names a draft that stands in part for another cause with that cause, never as busy (#309)', async () => {
    // Todoist: the draft is made, its close is turned away for another
    // reason than a busy server. It stands in part all the same.
    answers.create_task_with_subtasks = [
      createdButNot(Facts.partlySaved('status', Facts.plain('auth', 'HTTP 403')), 'Milch', 'Brot'),
    ];
    await openNew(vi.fn());
    addDraft('Milch');
    addDraft('Brot');
    create();
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toBe(
      '„Einkaufen“ wurde angelegt, die Unteraufgabe „Milch“ aber nur zum Teil, denn der Anbieter hat den Zugang abgelehnt (HTTP 403). Prüfe die Unteraufgabe. Die Unteraufgabe „Brot“ wurde danach nicht mehr angelegt. Du bearbeitest jetzt die angelegte Aufgabe; Speichern legt die Unteraufgabe mit an.',
    );
    expect(alert.textContent).not.toMatch(/ausgelastet/);
    expect(screen.getByText('Brot')).toBeTruthy();
  });

  it('names a draft whose answer was lost as one that may stand, and offers only the rest', async () => {
    // Review round 17 of #128: said "was not created" and offered again, it
    // was made twice.
    answers.create_task_with_subtasks = [
      createdButNot(Facts.plain('network', 'timed out'), 'Milch', 'Brot'),
    ];
    await openNew(vi.fn());
    addDraft('Milch');
    addDraft('Brot');
    create();
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain(
      '„Einkaufen“ wurde angelegt. Ob auch die Unteraufgabe „Milch“ angelegt wurde, ist unklar, denn die ' +
        'Verbindung zum Anbieter ist gescheitert (timed out). Prüfe die Unteraufgabe.',
    );
    expect(alert.textContent).toContain(
      'Die Unteraufgabe „Brot“ wurde danach nicht mehr angelegt. Du bearbeitest jetzt die angelegte Aufgabe; Speichern legt die Unteraufgabe mit an.',
    );
    expect(screen.queryByText('Milch')).toBeNull();
    expect(screen.getByText('Brot')).toBeTruthy();
  });

  it('only closes on a last draft whose answer was lost, saying it may stand', async () => {
    answers.create_task_with_subtasks = [
      createdButNot(Facts.plain('network', 'timed out'), 'Milch'),
    ];
    await openNew(vi.fn());
    addDraft('Milch');
    create();
    const note = await screen.findByText(/angelegt wurde, ist unklar/);
    expect(note.textContent).toContain('„Einkaufen“ wurde angelegt. Ob auch die Unteraufgabe „Milch“');
    expect(screen.queryByRole('button', { name: 'Anlegen' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Speichern' })).toBeNull();
  });

  it('edits a created task whose subtasks did not all follow, and saves its changes with them', async () => {
    // Stored with a day its create derived (started → pinned to today).
    const stands = { ...created('t-1', 'Einkaufen'), scheduled_date: '2026-10-24' } as Task;
    answers.create_task_with_subtasks = [
      () =>
        Promise.resolve(
          taskStands(stands, {
            subtasks: [created('t-2', 'Milch', 't-1')],
            ...subtasksStopped(Facts.busy(), 'Brot'),
          }),
        ),
    ];
    answers.save_task = [
      (args) => Promise.resolve(editSaved(args, { subtasks: [created('t-3', 'Brot', 't-1')] })),
    ];
    const onClose = vi.fn();
    await openNew(onClose);
    addDraft('Milch');
    addDraft('Brot');
    create();
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toBe(
      '„Einkaufen“ wurde angelegt, die Unteraufgabe „Brot“ aber nicht: der Anbieter ist gerade ausgelastet. Du bearbeitest jetzt die angelegte Aufgabe; Speichern legt die Unteraufgabe mit an. Versuche es später noch einmal.',
    );
    expect(onClose).not.toHaveBeenCalled();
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
    const [{ task, edited, subtasks }] = edits();
    expect(task).toEqual(stands);
    expect([edited.id, edited.title]).toEqual(['t-1', 'Einkaufen Samstag']);
    // The day the create stored is kept, though the form never showed it.
    expect(edited.scheduled_date).toBe('2026-10-24');
    // The task was not created again: only the draft left goes, under it.
    expect(subtasks).toEqual(['Brot']);
    expect(creations().map((c) => [c.task.title, c.subtasks])).toEqual([
      ['Einkaufen', ['Milch', 'Brot']],
    ]);
    expect(edits()).toHaveLength(1);
    expect(announce).toHaveBeenCalledWith(expect.stringContaining('Einkaufen Samstag'));
  });
});

describe('TaskDialog: a status change whose save stood in part', () => {
  const parent = created('t-1', 'Umzug');
  const done = (id: string, title: string) =>
    ({ ...created(id, title, 't-1'), status: 'completed' }) as Task;
  const waits = (task: Task) => ({ ...task, pending: 'not_sent' }) as Task;
  const boxes = done('t-2', 'Kisten');
  const power = done('t-3', 'Strom');
  /** The task took its new status, and not all of its assignees. */
  const partly = Facts.partlySaved('assignees', Facts.busy());

  async function completeParent(answer: Partial<TaskSaved>) {
    TASKS.current = [parent];
    answers.save_task = [(args) => Promise.resolve(editSaved(args, { others: 2, ...answer }))];
    answers.pending_changes = [() => Promise.resolve({ accounts: [], changes: [] })];
    render(<TaskDialog isOpen onClose={vi.fn()} task={parent} defaultListId="L1" />);
    fireEvent.change(screen.getByRole('combobox', { name: 'Status' }), {
      target: { value: 'completed' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    const note = await screen.findByText(/nur zum Teil gespeichert|nicht jede Aufgabe/i);
    expect(edits().map((e) => [e.status_chosen, e.edited.status])).toEqual([[true, 'completed']]);
    return note.textContent ?? '';
  }
  /** Nothing of the task's own came back with its failure. */
  const nothing = { rows: [], stopped: null };

  it('says nothing of the subtasks that took it', async () => {
    const said = await completeParent({
      there: nothing,
      own_failure: partly,
      followed: written({ saved: [boxes, power] }),
    });
    expect(said).not.toContain('Nicht jede Aufgabe');
  });

  it('says what of the family did not take it', async () => {
    const said = await completeParent({
      there: nothing,
      own_failure: partly,
      followed: written({ saved: [power], failures: [Facts.busy()] }),
    });
    expect(said).toMatch(/^Die Änderung ist nur zum Teil gespeichert/);
    // The failure's own reason, as on the phone (review round 18 of #128).
    expect(said).toContain(
      'Nicht jede Aufgabe darüber oder darunter hat den neuen Status übernommen: der Anbieter ist gerade ausgelastet.',
    );
  });

  it('says what waits beside a subtask that was turned away', async () => {
    // The task and the other subtask are kept on this device: "partly saved,
    // check what got through" alone would send the reader looking there.
    const said = await completeParent({
      there: { rows: [{ from: 't-1', task: waits(parent) }], stopped: null },
      followed: written({ saved: [waits(power)], failures: [Facts.busy()] }),
    });
    expect(said).toMatch(
      / 2 Änderungen sind bisher nur auf diesem Gerät gespeichert\. Aperio schickt sie weiter, sobald der Anbieter antwortet\.$/,
    );
  });

  it('says what of the family waits where the task itself was saved in part', async () => {
    const said = await completeParent({
      there: nothing,
      own_failure: partly,
      followed: written({ saved: [waits(boxes), waits(power)] }),
    });
    expect(said).toMatch(/ 2 Änderungen sind bisher nur auf diesem Gerät gespeichert\./);
  });

  it('says nothing of a family member whose save stood in part with its status', async () => {
    // Review round 21 of #128: it took the new status, yet the sentence said
    // it did not.
    const said = await completeParent({
      there: nothing,
      own_failure: partly,
      followed: written({ saved: [power], failures: [partly] }),
    });
    expect(said).not.toContain('Nicht jede Aufgabe');
  });
});

describe('TaskDialog: an edit that stopped at a full section (TODO B14)', () => {
  // Vikunja: the fields landed, the column the task was to go in is at its
  // limit. The editor used to say "saved" and the task stayed where it was.
  it('says the section is full, reloads and only closes', async () => {
    const task = created('t-1', 'Umzug');
    TASKS.current = [task];
    answers.save_task = [
      () =>
        Promise.reject(coreError(Facts.partlySaved('section', Facts.refused('section-full', 'vikunja-10004')))),
    ];
    const onClose = vi.fn();
    render(<TaskDialog isOpen onClose={onClose} task={task} defaultListId="L1" />);
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    const note = await screen.findByText(/nur zum Teil gespeichert/);
    expect(note.textContent).toBe(
      'Die Änderung ist nur zum Teil gespeichert: Sie brach bei der Zuordnung zum Abschnitt ab. Grund: der Abschnitt ist voll, der Anbieter lässt dort keine weitere Aufgabe zu. Prüfe, was angekommen ist.',
    );
    expect(invalidateData).toHaveBeenCalled();
    expect(screen.queryByRole('button', { name: 'Speichern' })).toBeNull();
    expect(edits()).toHaveLength(1);
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Schließen' }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});

describe('TaskDialog: a created task moved before its drafts are made', () => {
  it("says the move's sentence first when a draft then fails (#309)", async () => {
    // The drafts left are made under the moved task; one that fails says
    // what the move left behind before its own sentence.
    const OTHER: TaskList = { ...LIST, id: 'L3', name: 'Garten' } as unknown as TaskList;
    STORE.taskLists = [LIST, OTHER];
    STORE.selectedTaskListIds = new Set(['L1', 'L3']);
    answers.create_task_with_subtasks = [createdButNot(Facts.busy(), 'Brot')];
    // The copy stands in the new list, the original stayed in the old one.
    answers.save_task = [
      (args) => {
        const copy = {
          ...editAsked(args).edited,
          id: 't-9',
          original_left_in: { container: 'L1', deletion: 'busy' },
        } as Task;
        return Promise.resolve(taskStands(copy, subtasksStopped(Facts.busy(), 'Brot')));
      },
    ];
    await openNew();
    addDraft('Brot');
    create();
    await screen.findByRole('button', { name: 'Speichern' });
    fireEvent.change(screen.getByRole('combobox', { name: /^liste$/i }), {
      target: { value: 'L3' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    await waitFor(() => expect(edits()).toHaveLength(1));
    const alert = await screen.findByRole('alert');
    await waitFor(() => expect(alert.textContent).toMatch(/Haushalt/));
    expect(alert.textContent).toBe(
      '„Einkaufen“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht entfernen, weil der Anbieter gerade ausgelastet ist. Lösche es dort selbst; verschiebe es nicht noch einmal. ' +
        '„Einkaufen“ wurde angelegt, die Unteraufgabe „Brot“ aber nicht: der Anbieter ist gerade ausgelastet. Du bearbeitest jetzt die angelegte Aufgabe; Speichern legt die Unteraufgabe mit an. Versuche es später noch einmal.',
    );
    // The draft goes under the copy, never under the original left behind: the
    // editor is the one of the copy by now.
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    await waitFor(() => expect(edits()).toHaveLength(2));
    expect(edits().map((e) => [e.task.id, e.subtasks])).toEqual([
      ['t-1', ['Brot']],
      ['t-9', ['Brot']],
    ]);
  });
});

describe('TaskDialog: the edit of a created task keeps the drafts guard', () => {
  it('blocks a save that would make the drafts left on a list without subtasks', async () => {
    STORE.taskLists = [LIST, FLAT_LIST];
    STORE.selectedTaskListIds = new Set(['L1', 'L2']);
    answers.create_task_with_subtasks = [createdButNot(Facts.busy(), 'Brot')];
    await openNew();
    addDraft('Brot');
    create();
    await screen.findByRole('button', { name: 'Speichern' });
    fireEvent.change(screen.getByRole('combobox', { name: /^liste$|^list$/i }), {
      target: { value: 'L2' },
    });
    // Said where the drafts are, before anything is sent.
    expect(screen.getByText(/unterstützt keine Unteraufgaben/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    expect(
      (await screen.findByRole('alert')).textContent,
    ).toBe('Die gewählte Liste unterstützt keine Unteraufgaben. Entferne die Entwürfe oder wähle eine andere Liste.');
    expect(edits()).toHaveLength(0);
  });
});

/**
 * A subtask added to a task that stands, whose parent the core then opens
 * again (decision 277): the subtask is made, so a busy answer to the parent's
 * update is said beside it, the field empties so adding again does not make it
 * twice, and the rows read again.
 */
describe('TaskDialog: a subtask added before its parent met a busy provider', () => {
  it('says what did not follow, empties the field and reads again', async () => {
    const full = (task: Task) =>
      ({ ...task, priority: 'medium', effort: 'medium', assignees: [], reminders: [] }) as Task;
    const parent = full({ ...created('p1', 'Einkaufen'), status: 'completed' } as Task);
    TASKS.current = [parent];
    answers.create_subtask = [
      () =>
        Promise.resolve({
          task: full(created('c1', 'Milch', 'p1')),
          above: written({ failures: [Facts.busy()] }),
        }),
    ];
    render(<TaskDialog isOpen onClose={() => {}} task={parent} />);
    addDraft('Milch');
    await waitFor(() =>
      expect(announce.mock.calls).toEqual([
        [
          'Unteraufgabe „Milch" hinzugefügt. Nicht jede Aufgabe darüber oder darunter hat den ' +
            'neuen Status übernommen: der Anbieter ist gerade ausgelastet.',
        ],
      ]),
    );
    expect(
      (screen.getByLabelText('Titel der neuen Unteraufgabe') as HTMLInputElement).value,
    ).toBe('');
    expect(invalidateData).toHaveBeenCalled();
    expect(invokeMock.mock.calls.filter((c) => c[0] === 'create_subtask')).toHaveLength(1);
  });

  it('empties the field when the subtask itself stands in part', async () => {
    // Vikunja: the task is made, then its parent link is turned away busy.
    const full = (task: Task) =>
      ({ ...task, priority: 'medium', effort: 'medium', assignees: [], reminders: [] }) as Task;
    const parent = full(created('p1', 'Einkaufen'));
    TASKS.current = [parent];
    answers.create_subtask = [
      () => Promise.reject(coreError(Facts.partlySaved('parent', Facts.busy()))),
    ];
    render(<TaskDialog isOpen onClose={() => {}} task={parent} />);
    addDraft('Milch');
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith(expect.stringMatching(/nur zum Teil gespeichert/)),
    );
    // Adding again would make it twice.
    expect(
      (screen.getByLabelText('Titel der neuen Unteraufgabe') as HTMLInputElement).value,
    ).toBe('');
    expect(invalidateData).toHaveBeenCalled();
  });
});
