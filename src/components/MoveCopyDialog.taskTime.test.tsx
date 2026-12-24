import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared';

import type { Task, TaskList } from '../api/types';
import { MoveCopyDialog } from './MoveCopyDialog';

/**
 * A task with a time moved or copied into a list that keeps whole days only
 * (Google Tasks, Exchange): the server would drop the time without an error.
 * The dialog asks first, as the editor does, and the answer writes the task
 * and its subtasks without times (review round 3; Toni: "gleich mit ins
 * Paket").
 */

/** What a saved task says of what has not reached its provider yet. */
const answer = vi.hoisted(() => ({ pending: null as string | null }));
const invokeMock = vi.hoisted(() =>
  vi.fn((command: string, payload?: unknown) => {
    if (command === 'update_task') {
      const saved = (payload as { task: Record<string, unknown> }).task;
      return Promise.resolve({ ...saved, pending: answer.pending });
    }
    if (command === 'pending_changes') return Promise.resolve({ accounts: [], changes: [] });
    if (command === 'create_task') {
      const request = (payload as { request: Record<string, unknown> }).request;
      return Promise.resolve({ ...request, id: `copy-${String(request.title)}` });
    }
    return Promise.resolve([]);
  }),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const TIMED = {
  id: 'L1',
  name: 'Haushalt',
  read_only: false,
  account_id: 'local',
  task_capabilities: DEFAULT_TASK_CAPABILITIES,
} as unknown as TaskList;
/** Whole days only, as Google Tasks and Exchange keep them. */
const DAYS = {
  id: 'L2',
  name: 'Google',
  read_only: false,
  account_id: 'acc-google',
  task_capabilities: { ...DEFAULT_TASK_CAPABILITIES, task_time_of_day: false },
} as unknown as TaskList;

const task = (fields: Partial<Record<string, unknown>>): Task =>
  ({
    id: 'task-1',
    list_id: 'L1',
    parent_id: null,
    title: 'Arzt anrufen',
    description: null,
    status: 'open',
    priority: 'medium',
    effort: 'medium',
    assignees: [],
    reminders: [],
    section_id: null,
    color_label: null,
    recurrence: null,
    deadline_reminder_days: null,
    scheduled_date: '2026-12-14',
    scheduled_time: '10:00:00',
    scheduled_end_time: null,
    deadline_date: null,
    deadline_time: null,
    ...fields,
  }) as unknown as Task;
const PARENT = task({});
const CHILD = task({
  id: 'task-2',
  parent_id: 'task-1',
  title: 'Rezept abholen',
  scheduled_date: '2026-12-15',
  scheduled_time: '09:00:00',
});

const FAMILY = vi.hoisted(() => ({ tasks: [] as unknown[] }));
const STORE = {
  calendars: [],
  taskLists: [TIMED, DAYS],
  selectedCalendarIds: new Set<string>(),
  selectedTaskListIds: new Set(['L1', 'L2']),
  sectionsByList: {},
  sectionsWritten: {},
  sectionsReadFailure: {},
  loadSections: () => Promise.resolve(),
  needSections: () => {},
};
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({
  useViewState: () => ({ showHiddenCalendarTargets: false, showHiddenTaskListTargets: false }),
}));
vi.mock('../state/useTasks', () => ({ useTasks: () => FAMILY }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: () => {} }),
}));
const announced = vi.hoisted(() => [] as string[]);
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (said: string) => announced.push(said),
}));

const writes = () =>
  invokeMock.mock.calls.filter((c) => c[0] === 'update_task' || c[0] === 'create_task');
const written = () =>
  writes().map(
    ([command, payload]) =>
      (command === 'update_task'
        ? (payload as { task: Record<string, unknown> }).task
        : (payload as { request: Record<string, unknown> }).request) as Record<string, unknown>,
  );

async function pressInto(mode: 'move' | 'copy', name: RegExp) {
  render(
    <div id="app-root">
      <MoveCopyDialog isOpen onClose={() => {}} target={{ kind: 'task', task: PARENT, defaultMode: mode }} />
    </div>,
  );
  const picker = (await screen.findByRole('combobox', { name: /liste/i })) as HTMLSelectElement;
  fireEvent.change(picker, { target: { value: 'L2' } });
  fireEvent.click(screen.getByRole('button', { name }));
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  FAMILY.tasks = [];
  announced.length = 0;
  answer.pending = null;
});

describe('MoveCopyDialog → a task with a time into a list that keeps whole days', () => {
  it('asks on Move before writing, naming the subtask, and writes nothing on Abbrechen', async () => {
    FAMILY.tasks = [PARENT, CHILD];
    await pressInto('move', /^verschieben$/i);
    const question = await screen.findByRole('dialog', { name: 'Ohne Uhrzeiten verschieben?' });
    expect(question.textContent).toMatch(
      /„Google“ speichert nur ganze Tage: Die Uhrzeiten der Aufgabe und einer Unteraufgabe gingen dort verloren\. Ohne Uhrzeiten verschieben\?/,
    );
    expect(writes()).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Ohne Uhrzeiten verschieben?' })).toBeNull(),
    );
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(writes()).toHaveLength(0);
  });

  it('moves the task and its subtask without their times once the answer is yes', async () => {
    FAMILY.tasks = [PARENT, CHILD];
    await pressInto('move', /^verschieben$/i);
    const question = await screen.findByRole('dialog', { name: 'Ohne Uhrzeiten verschieben?' });
    fireEvent.click(within(question).getByRole('button', { name: 'Ohne Uhrzeiten verschieben' }));
    await waitFor(() => expect(writes()).toHaveLength(2));
    for (const row of written()) {
      expect(row.list_id).toBe('L2');
      expect(row.scheduled_date).not.toBeNull();
      expect(row.scheduled_time).toBeNull();
    }
  });

  it('writes the subtasks it asked about, though another arrives while it asks', async () => {
    // Review round 4: the yes runs the press's own move, as the phone does.
    FAMILY.tasks = [PARENT, CHILD];
    const view = render(
      <div id="app-root">
        <MoveCopyDialog
          isOpen
          onClose={() => {}}
          target={{ kind: 'task', task: PARENT, defaultMode: 'move' }}
        />
      </div>,
    );
    const picker = (await screen.findByRole('combobox', { name: /liste/i })) as HTMLSelectElement;
    fireEvent.change(picker, { target: { value: 'L2' } });
    fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
    await screen.findByRole('dialog', { name: 'Ohne Uhrzeiten verschieben?' });
    // A refresh brings another subtask while the question is open.
    FAMILY.tasks = [PARENT, CHILD, { ...CHILD, id: 'task-3', title: 'Neu' } as unknown as Task];
    view.rerender(
      <div id="app-root">
        <MoveCopyDialog
          isOpen
          onClose={() => {}}
          target={{ kind: 'task', task: PARENT, defaultMode: 'move' }}
        />
      </div>,
    );
    const question = screen.getByRole('dialog', { name: 'Ohne Uhrzeiten verschieben?' });
    fireEvent.click(within(question).getByRole('button', { name: 'Ohne Uhrzeiten verschieben' }));
    await waitFor(() => expect(writes()).toHaveLength(2));
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(written().map((row) => row.id)).toEqual(['task-1', 'task-2']);
  });

  it('asks on Copy too, and copies without times once the answer is yes', async () => {
    await pressInto('copy', /^kopieren$/i);
    const question = await screen.findByRole('dialog', { name: 'Ohne Uhrzeit kopieren?' });
    expect(writes()).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Ohne Uhrzeit kopieren' }));
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(written()[0].list_id).toBe('L2');
    expect(written()[0].scheduled_date).toBe('2026-12-14');
    expect(written()[0].scheduled_time).toBeNull();
  });

  it('says that it is only on this device where no provider has the task yet', async () => {
    answer.pending = 'not_sent';
    const waiting = task({ id: 'aperio-new-1', was: 'aperio-new-1', scheduled_time: null });
    render(
      <div id="app-root">
        <MoveCopyDialog
          isOpen
          onClose={() => {}}
          target={{ kind: 'task', task: waiting, defaultMode: 'move' }}
        />
      </div>,
    );
    const picker = (await screen.findByRole('combobox', { name: /liste/i })) as HTMLSelectElement;
    fireEvent.change(picker, { target: { value: 'L2' } });
    fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
    await waitFor(() => expect(announced).toHaveLength(1));
    expect(announced[0]).toMatch(/^„Arzt anrufen" wurde verschoben\. Auf diesem Gerät gespeichert\./);
  });

  it('asks nothing for a task without a time', async () => {
    render(
      <div id="app-root">
        <MoveCopyDialog
          isOpen
          onClose={() => {}}
          target={{ kind: 'task', task: task({ scheduled_time: null }), defaultMode: 'move' }}
        />
      </div>,
    );
    const picker = (await screen.findByRole('combobox', { name: /liste/i })) as HTMLSelectElement;
    fireEvent.change(picker, { target: { value: 'L2' } });
    fireEvent.click(screen.getByRole('button', { name: /^verschieben$/i }));
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(screen.queryByRole('dialog', { name: 'Ohne Uhrzeit verschieben?' })).toBeNull();
  });
});
