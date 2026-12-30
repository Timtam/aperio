import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared/testing/capabilities';

import type { Task, TaskList } from '../api/types';
import { MoveCopyDialog } from './MoveCopyDialog';
import { WITHOUT_TIME, asksFirst, isDone, wentOut } from '@aperio/shared/testing/taskActions';

/**
 * A task moved or copied from its dialog: the core asks, writes and says what became of it.
 */

const invokeMock = vi.hoisted(() => vi.fn<[string, unknown?], Promise<unknown>>());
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

const TASK = {
  id: 'task-1',
  list_id: 'L1',
  parent_id: null,
  title: 'Arzt anrufen',
  status: 'open',
  priority: 'medium',
  section_id: null,
} as unknown as Task;

const STORE = {
  calendars: [],
  taskLists: [TIMED, DAYS],
  selectedCalendarIds: new Set<string>(),
  selectedTaskListIds: new Set(['L1', 'L2']),
};
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: () => {} }),
}));
const announced = vi.hoisted(() => [] as string[]);
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (said: string) => announced.push(said),
}));

/** The host answers `answer` to the move or the copy. */
function answering(answer: (payload: unknown) => unknown) {
  invokeMock.mockImplementation(async (command, payload) =>
    command === 'move_family' || command === 'copy_task' ? answer(payload) : [],
  );
}
const onClose = vi.fn();

async function pressInto(mode: 'move' | 'copy', name: string) {
  // Stands before the dialog does, as in the app: a dialog moved into it later
  // would be built anew.
  const root = document.body.appendChild(document.createElement('div'));
  root.id = 'app-root';
  const target = { kind: 'task', task: TASK, defaultMode: mode } as const;
  render(<MoveCopyDialog isOpen onClose={onClose} target={target} />, { container: root });
  const picker = (await screen.findByRole('combobox', { name: /liste/i })) as HTMLSelectElement;
  fireEvent.change(picker, { target: { value: 'L2' } });
  fireEvent.click(screen.getByRole('button', { name }));
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockReset();
  onClose.mockClear();
  announced.length = 0;
});

describe('MoveCopyDialog → a task', () => {
  const moves = () => wentOut(invokeMock.mock.calls, 'move_family');
  const question = () => screen.findByRole('dialog', { name: 'Ohne Uhrzeit?' });

  it('is asked about first, and goes nowhere on Abbrechen', async () => {
    answering(asksFirst(WITHOUT_TIME, isDone('Verschoben.')));
    await pressInto('move', 'Verschieben');
    fireEvent.click(within(await question()).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Ohne Uhrzeit?' })).toBeNull());
    expect(moves()).toEqual([]);
    // The dialog is still there to choose another list.
    expect(screen.getByRole('button', { name: 'Verschieben' })).toBeEnabled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('goes to the list that was picked once the answer is yes', async () => {
    answering(asksFirst(WITHOUT_TIME, isDone('Verschoben.')));
    await pressInto('move', 'Verschieben');
    fireEvent.click(within(await question()).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    const [{ family }] = moves();
    expect([family.task.id, family.target]).toEqual(['task-1', { list_id: 'L2', section_id: null }]);
    expect(announced).toEqual(['Verschoben.']);
  });

  it('is copied there', async () => {
    answering(() => isDone('Kopiert.'));
    await pressInto('copy', 'Kopieren');
    await waitFor(() => expect(announced).toEqual(['Kopiert.']));
    const [{ copy }] = wentOut(invokeMock.mock.calls, 'copy_task');
    expect([copy.task.id, copy.target]).toEqual(['task-1', { list_id: 'L2', section_id: null }]);
  });

  it('leaves the dialog open to try again where nothing of it stands', async () => {
    answering(() => isDone('Das ging nicht.', { stands: 'nothing' }));
    await pressInto('move', 'Verschieben');
    expect((await screen.findByRole('alert')).textContent).toBe('Das ging nicht.');
    expect(screen.getByRole('button', { name: 'Verschieben' })).toBeEnabled();
  });

  it('can only be closed where part of it stands', async () => {
    answering(() => isDone('Ohne „Milch“ verschoben.', { stands: 'partly' }));
    await pressInto('move', 'Verschieben');
    await screen.findByText('Ohne „Milch“ verschoben.');
    expect(screen.queryByRole('button', { name: 'Verschieben' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Schließen' }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('of a list only to read is only copied, into a list that takes it', async () => {
    answering(asksFirst(WITHOUT_TIME, isDone('Kopiert.')));
    STORE.taskLists = [{ ...TIMED, read_only: true }, DAYS];
    const target = { kind: 'task', task: TASK } as const;
    render(<MoveCopyDialog isOpen onClose={onClose} target={target} />);
    expect(screen.getByText(/Aus dieser Liste lässt sich nur kopieren/)).toBeTruthy();
    expect(screen.queryByRole('radio')).toBeNull();
    const picker = screen.getByRole<HTMLSelectElement>('combobox', { name: /liste/i });
    expect([picker.value, picker.options.length]).toEqual(['L2', 1]);
    expect(screen.getByRole('button', { name: 'Kopieren' })).toBeEnabled();
    STORE.taskLists = [TIMED, DAYS];
  });
});
