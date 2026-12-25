import { beforeEach, describe, expect, it, vi } from 'vitest';

import { currentUserMemo } from '@aperio/shared';
import type { StatusesWritten } from '@aperio/shared';

import { aTask } from '../testing/pendingChanges';
import { taskStands } from '../testing/taskEdit';
import { statusTaken, subtaskStands, TASK_GONE, written } from '../testing/taskStatus';

/**
 * A write that had to find out who the user is at a provider says so
 * (`person_found`), and who shows the lists there asks again. Every request
 * that changes a status or lets a family follow has to pass that on, on both
 * devices.
 */

const { invokeMock, ffi } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  ffi: {
    changeTaskStatusJson: vi.fn(),
    saveTaskJson: vi.fn(),
    createTaskWithSubtasksJson: vi.fn(),
    createSubtaskJson: vi.fn(),
    deleteTaskJson: vi.fn(),
  },
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('../../mobile/modules/cal-ffi', () => ({ default: ffi }));
const { pushMock } = vi.hoisted(() => ({ pushMock: vi.fn() }));
vi.mock('../../mobile/src/api/syncTriggers', () => ({ scheduleBackgroundPush: pushMock }));

type Client = Pick<
  typeof import('./client'),
  'changeTaskStatus' | 'saveTask' | 'createTaskWithSubtasks' | 'createSubtask' | 'deleteTask'
>;

const TODAY = '2026-12-25';
const TASK = aTask({ id: 'root', title: 'Umzug' });
const { id: _id, list_id: LIST, ...FIELDS } = TASK;
const EDIT = {
  task: TASK,
  edited: { ...TASK, title: 'Umzug!' },
  status_chosen: false,
  without_times: false,
  subtasks: ['Kartons'],
  today: TODAY,
};
const CREATION = { list_id: LIST, task: FIELDS, subtasks: ['Kartons'], today: TODAY };
const CHANGE = { task: TASK, status: 'completed' as const, today: TODAY };
const SUBTASK = { parent: TASK, title: 'Kartons', today: TODAY };
const DELETION = { task: TASK, today: TODAY };

/** Each request, what it sends on both devices, and its answer. */
const REQUESTS: {
  name: keyof Client;
  ask: (client: Client) => Promise<unknown>;
  command: string;
  args: unknown;
  json: keyof typeof ffi;
  sent: unknown;
  answer: (followed: StatusesWritten) => unknown;
}[] = [
  {
    name: 'changeTaskStatus',
    ask: (client) => client.changeTaskStatus(CHANGE),
    command: 'change_task_status',
    args: { change: CHANGE },
    json: 'changeTaskStatusJson',
    sent: CHANGE,
    answer: (followed) => statusTaken(TASK, 'completed', followed),
  },
  {
    name: 'saveTask',
    ask: (client) => client.saveTask(EDIT),
    command: 'save_task',
    args: { edit: EDIT },
    json: 'saveTaskJson',
    sent: EDIT,
    answer: (followed) => taskStands(EDIT.edited, { followed }),
  },
  {
    name: 'createTaskWithSubtasks',
    ask: (client) => client.createTaskWithSubtasks(CREATION),
    command: 'create_task_with_subtasks',
    args: { new: CREATION },
    json: 'createTaskWithSubtasksJson',
    sent: CREATION,
    answer: (followed) => taskStands(TASK, { followed }),
  },
  {
    name: 'createSubtask',
    ask: (client) => client.createSubtask(SUBTASK),
    command: 'create_subtask',
    args: { subtask: SUBTASK },
    json: 'createSubtaskJson',
    sent: SUBTASK,
    answer: (above) => ({ ...subtaskStands(TASK), above }),
  },
  {
    name: 'deleteTask',
    ask: (client) => client.deleteTask(DELETION),
    command: 'delete_task',
    args: { deletion: DELETION },
    json: 'deleteTaskJson',
    sent: DELETION,
    answer: (above) => ({ ...TASK_GONE, above }),
  },
];

/** Whether a list whose person could not be read asks again after `writing`. */
async function asksAgain(writing: () => Promise<unknown>): Promise<boolean> {
  const memo = currentUserMemo(() => Promise.reject(new Error('no answer')));
  const told = vi.fn();
  const stop = memo.subscribe(told);
  await memo.forList('L1');
  await writing();
  stop();
  return told.mock.calls.length > 0;
}

const desktop = (): Promise<Client> => import('./client');
const PHONE = '../../mobile/src/api/client';
const phone = (): Promise<Client> => import(/* @vite-ignore */ PHONE);

beforeEach(() => {
  invokeMock.mockReset();
  pushMock.mockReset();
  for (const call of Object.values(ffi)) call.mockReset();
});

describe('a person a write found out', () => {
  it.each(REQUESTS)('is passed on by $name on the desktop', async (request) => {
    const client = await desktop();
    const answer = request.answer(written({ person_found: true }));
    invokeMock.mockResolvedValue(answer);
    expect(await asksAgain(async () => expect(await request.ask(client)).toBe(answer))).toBe(true);
    expect(invokeMock.mock.calls).toEqual([[request.command, request.args]]);

    invokeMock.mockResolvedValue(request.answer(written()));
    expect(await asksAgain(() => request.ask(client))).toBe(false);
  });

  it.each(REQUESTS)('is passed on by $name on the phone', async (request) => {
    const client = await phone();
    const answer = request.answer(written({ person_found: true }));
    ffi[request.json].mockResolvedValue(JSON.stringify(answer));
    expect(await asksAgain(async () => expect(await request.ask(client)).toEqual(answer))).toBe(
      true,
    );
    expect(ffi[request.json].mock.calls.map(([sent]) => JSON.parse(sent))).toEqual([request.sent]);
    // What it wrote goes to the user's other devices.
    expect(pushMock).toHaveBeenCalled();

    ffi[request.json].mockResolvedValue(JSON.stringify(request.answer(written())));
    expect(await asksAgain(() => request.ask(client))).toBe(false);
  });
});
