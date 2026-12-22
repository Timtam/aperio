import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { Task } from '../api/types';

/**
 * A task moved with its subtasks, on both surfaces (decision 277): once the
 * task itself moved, a subtask the provider turns away never reads as
 * "nothing was changed". A busy provider leaves the move partly saved; any
 * other refusal becomes an error that may have landed. The phone has no test
 * runner of its own, so its module runs here, next to the desktop's.
 */

const { invokeMock, phoneUpdateTask } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  phoneUpdateTask: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('../../mobile/src/api/calendar', () => ({
  getEventById: vi.fn(),
  getWholeSeries: vi.fn(),
}));
vi.mock('../../mobile/src/api/client', () => ({
  createTask: vi.fn(),
  updateTask: phoneUpdateTask,
}));

import { moveTaskToList as desktopMoveTaskToList } from './moveActions';
import { writeErrorOf } from '@aperio/shared';
import { Facts, coreError } from '../testing/coreErrors';

/** The phone's module, through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_MOVE_ACTIONS = '../../mobile/src/state/moveActions';
type MoveTaskToList = (
  task: Task,
  targetListId: string,
  children: Task[],
  sectionId: string | null,
  options?: { withoutTimes?: boolean },
) => Promise<Task[]>;
async function phoneMoveTaskToList(...args: Parameters<MoveTaskToList>): Promise<Task[]> {
  const phoneModule = (await import(/* @vite-ignore */ PHONE_MOVE_ACTIONS)) as {
    moveTaskToList: MoveTaskToList;
  };
  return phoneModule.moveTaskToList(...args);
}

const task = (id: string, parent: string | null = null) =>
  ({ id, list_id: 'L1', title: id, parent_id: parent, section_id: null }) as unknown as Task;

/** Both surfaces' write, answering the parent and then failing the child. */
function answer(childFails: unknown) {
  const reply = (moved: Task) =>
    moved.parent_id == null
      ? Promise.resolve({ ...moved, id: 'p-new' })
      : Promise.reject(childFails);
  invokeMock.mockImplementation((_cmd: string, args: { task: Task }) => reply(args.task));
  phoneUpdateTask.mockImplementation((moved: Task) => reply(moved));
}

const surfaces = [
  ['desktop', desktopMoveTaskToList],
  ['phone', phoneMoveTaskToList],
] as const;

beforeEach(() => {
  invokeMock.mockReset();
  phoneUpdateTask.mockReset();
});

describe('moveTaskToList: a subtask turned away after its parent moved (277)', () => {
  /** What the move rejects with, after the parent moved and the child failed. */
  const failureOf = (move: (typeof surfaces)[number][1]) =>
    move(task('p'), 'L2', [task('c', 'p')], null).then(
      () => null,
      (e: unknown) => e,
    );

  it.each(surfaces)('%s: a busy provider leaves the move partly saved', async (_name, move) => {
    answer(coreError(Facts.busy()));
    const err = await failureOf(move);
    expect(writeErrorOf(err)).toEqual(Facts.partlySaved('subtasks', Facts.busy()));
    expect(err).toMatchObject({
      code: 'network',
      // The parent's row goes along, for the surface to say (B14), and the
      // subtask still in the old list, for the sentence to name.
      moved: [expect.objectContaining({ id: 'p-new' })],
      missing: ['c'],
    });
  });

  it.each(surfaces)('%s: a refusal reads as may have landed', async (_name, move) => {
    answer(coreError(Facts.plain('not_found', 'gone')));
    const err = await failureOf(move);
    expect(writeErrorOf(err)).toEqual(
      Facts.partlySaved('subtasks', Facts.plain('not_found', 'gone')),
    );
    expect(err).toMatchObject({
      code: 'network',
      // The parent's row goes along, for the surface to say (B14), and the
      // subtask still in the old list, for the sentence to name.
      moved: [expect.objectContaining({ id: 'p-new' })],
      missing: ['c'],
    });
  });

  it.each(surfaces)('%s: the parent itself keeps its own error', async (_name, move) => {
    const busy = coreError(Facts.busy());
    invokeMock.mockRejectedValue(busy);
    phoneUpdateTask.mockRejectedValue(busy);
    // As it came: no rows of a move that did not happen.
    await expect(move(task('p'), 'L2', [task('c', 'p')], null)).rejects.toBe(busy);
  });
});

describe('moveTaskToList: without times, as answered for a list that keeps whole days', () => {
  const timed = (id: string, parent: string | null = null) =>
    ({
      ...task(id, parent),
      scheduled_date: '2026-12-14',
      scheduled_time: '10:00:00',
      scheduled_end_time: '11:00:00',
      deadline_date: '2026-12-15',
      deadline_time: '18:00:00',
    }) as unknown as Task;
  const sent = () => [
    ...invokeMock.mock.calls.map(([, args]) => (args as { task: Task }).task),
    ...phoneUpdateTask.mock.calls.map(([moved]) => moved as Task),
  ];

  it.each(surfaces)('%s: the task and its subtask keep their days, not their times', async (_n, move) => {
    invokeMock.mockImplementation((_cmd: string, args: { task: Task }) =>
      Promise.resolve({ ...args.task, id: `${args.task.id}-new` }),
    );
    phoneUpdateTask.mockImplementation((moved: Task) => Promise.resolve({ ...moved, id: `${moved.id}-new` }));
    await move(timed('p'), 'L2', [timed('c', 'p')], null, { withoutTimes: true });
    const rows = sent();
    expect(rows).toHaveLength(2);
    for (const row of rows) {
      expect(row.list_id).toBe('L2');
      expect(row.scheduled_date).toBe('2026-12-14');
      expect(row.deadline_date).toBe('2026-12-15');
      expect(row.scheduled_time).toBeNull();
      expect(row.scheduled_end_time).toBeNull();
      expect(row.deadline_time).toBeNull();
    }
  });

  it.each(surfaces)('%s: without the answer the times go along', async (_n, move) => {
    invokeMock.mockImplementation((_cmd: string, args: { task: Task }) => Promise.resolve(args.task));
    phoneUpdateTask.mockImplementation((moved: Task) => Promise.resolve(moved));
    await move(timed('p'), 'L2', [], null);
    expect(sent()[0].scheduled_time).toBe('10:00:00');
  });
});
