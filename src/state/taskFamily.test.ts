import { describe, expect, it, vi } from 'vitest';

import {
  copyFamily,
  descendantsOf,
  moveFamily,
  stoppedOf,
  taskCopy,
  writeErrorOf,
  type TaskCopy,
  type TaskSave,
} from '@aperio/shared';
import type { Task } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';

/** A task goes to another list with its whole family (E13), on the desktop and on
 *  the phone alike. */

const task = (id: string, parent: string | null = null, more: Partial<Task> = {}) =>
  ({ id, list_id: 'L1', title: id, parent_id: parent, section_id: 's0', ...more }) as Task;

/** Paket > Milch > Hafer, Paket > Brot, and a task of its own. */
const paket = task('Paket');
const milch = task('Milch', 'Paket');
const hafer = task('Hafer', 'Milch');
const brot = task('Brot', 'Paket');
const all = [hafer, task('Fremd'), brot, milch, paket];

const L2 = { listId: 'L2', sectionId: null };

/** Another store: each row gets a new id there. */
const there = (row: Task) => Promise.resolve({ ...row, id: `${row.id}-new` });

describe('descendantsOf', () => {
  it('finds every subtask, however deep, each after its parent', () => {
    const ids = descendantsOf('Paket', all).map((row) => row.id);
    expect([...ids].sort()).toEqual(['Brot', 'Hafer', 'Milch']);
    expect(ids.indexOf('Hafer')).toBeGreaterThan(ids.indexOf('Milch'));
    expect(descendantsOf('Brot', all)).toEqual([]);
  });

  it('leaves one on its way out behind, with what is below it', () => {
    const rows = [paket, { ...milch, pending: 'deleting' } as Task, hafer, brot];
    expect(descendantsOf('Paket', rows).map((row) => row.id)).toEqual(['Brot']);
    const edited = [paket, { ...milch, pending: 'not_sent' } as Task];
    expect(descendantsOf('Paket', edited).map((row) => row.id)).toEqual(['Milch']);
  });

  it('finds those of a task that got its provider\'s name since', () => {
    const rows = [{ ...paket, was: 'aperio-new-1' } as Task, milch, brot];
    const ids = descendantsOf('aperio-new-1', rows).map((row) => row.id);
    expect(ids.sort()).toEqual(['Brot', 'Milch']);
  });

  it('ends where a provider delivers a circle', () => {
    const circle = [task('a', 'b'), task('b', 'a')];
    expect(descendantsOf('a', circle).map((row) => row.id)).toEqual(['b']);
  });
});

describe('moveFamily', () => {
  it('takes everyone along, each under the new row of its parent', async () => {
    const save = vi.fn((row: Task, _how: TaskSave) => there(row));
    const moved = await moveFamily(paket, [milch, hafer, brot], { ...L2, sectionId: 's9' }, save);
    expect(moved.map((row) => [row.id, row.parent_id])).toEqual([
      ['Paket-new', null],
      ['Milch-new', 'Paket-new'],
      ['Hafer-new', 'Milch-new'],
      ['Brot-new', 'Paket-new'],
    ]);
    for (const row of moved) expect([row.list_id, row.section_id]).toEqual(['L2', 's9']);
    // Each says what it was made from and which list it leaves.
    expect(save.mock.calls.map(([, how]) => how)).toEqual(
      [paket, milch, hafer, brot].map((before) => ({ before, previousListId: 'L1' })),
    );
  });

  it('leaves nobody behind who hangs on the new name of the task', async () => {
    const opened = { ...paket, id: 'aperio-new-1' };
    const save = vi.fn((row: Task, _how: TaskSave) => there(row));
    const moved = await moveFamily(opened, [milch, hafer], L2, save);
    const root = 'aperio-new-1-new';
    expect(moved.map((row) => row.parent_id)).toEqual([null, root, 'Milch-new']);
  });

  const timed = {
    scheduled_date: '2026-12-14',
    scheduled_time: '10:00:00',
    scheduled_end_time: '11:00:00',
    deadline_date: '2026-12-15',
    deadline_time: '18:00:00',
  };
  it.each([true, false])('keeps the days, and the times unless told: %s', async (withoutTimes) => {
    const rows = [task('p', null, timed), task('c', 'p', timed)];
    const moved = await moveFamily(rows[0], [rows[1]], { ...L2, withoutTimes }, there);
    const none = { scheduled_time: null, scheduled_end_time: null, deadline_time: null };
    for (const row of moved) {
      expect(row).toMatchObject(withoutTimes ? { ...timed, ...none } : timed);
    }
  });

  /** What a move rejects with whose save of `failing` fails with `err`. */
  const stoppedAt = (failing: string, err: unknown) =>
    moveFamily(paket, [milch, hafer, brot], L2, (row) =>
      row.id === failing ? Promise.reject(err) : there(row),
    ).then(
      () => null,
      (e: unknown) => e,
    );

  it.each([
    ['a busy provider', Facts.busy()],
    ['a refusal', Facts.plain('not_found', 'gone')],
  ])('%s at a subtask leaves the move partly saved', async (_name, cause) => {
    // Never "nothing was changed": the task itself moved (277).
    const err = await stoppedAt('Milch', coreError(cause));
    expect(writeErrorOf(err)).toEqual(Facts.partlySaved('subtasks', cause));
    expect(err).toMatchObject({
      code: 'network',
      // For the surface to say: what came back, and who did not go.
      moved: [{ id: 'Paket-new' }],
    });
    expect(stoppedOf(err)).toMatchObject({ missing: ['Milch', 'Hafer', 'Brot'], detached: false });
  });

  it('says that one still to go lost its parent already', async () => {
    const err = await stoppedAt('Hafer', coreError(Facts.busy()));
    expect(stoppedOf(err)).toMatchObject({ missing: ['Hafer', 'Brot'], detached: true });
  });

  it('keeps the error of the task itself as it came', async () => {
    const busy = coreError(Facts.busy());
    expect(await stoppedAt('Paket', busy)).toBe(busy);
  });
});

describe('copyFamily', () => {
  it('copies everyone, each under the copy of its parent, with nobody assigned', async () => {
    const bob = { id: '3', name: 'bob', email: null };
    const made: TaskCopy[] = [];
    const create = (copy: TaskCopy) => {
      made.push(copy);
      return Promise.resolve({ ...copy, id: `${copy.title}-new` } as Task);
    };
    const root = task('Paket', 'elsewhere', {
      assignees: [bob],
      scheduled_date: '2026-12-14',
      scheduled_time: '10:00:00',
      scheduled_end_time: '11:00:00',
    });
    await copyFamily(root, [milch, hafer, brot], L2, create);
    expect(made.map((copy) => [copy.title, copy.parent_id])).toEqual([
      ['Paket', null],
      ['Milch', 'Paket-new'],
      ['Hafer', 'Milch-new'],
      ['Brot', 'Paket-new'],
    ]);
    expect(made[0]).toMatchObject({
      list_id: 'L2',
      section_id: null,
      assignees: [],
      // A block stays a block.
      scheduled_time: '10:00:00',
      scheduled_end_time: '11:00:00',
    });
  });

  it('leaves the copy partly saved where a subtask fails', async () => {
    const busy = Facts.busy();
    const create = (copy: TaskCopy) =>
      copy.title === 'Hafer'
        ? Promise.reject(coreError(busy))
        : Promise.resolve({ ...copy, id: `${copy.title}-new` } as Task);
    const err = await copyFamily(paket, [milch, hafer], L2, create).catch((e: unknown) => e);
    expect(writeErrorOf(err)).toEqual(Facts.partlySaved('subtasks', busy));
  });
});

describe('taskCopy', () => {
  it('keeps all a new task can start with, and no more', () => {
    const copy = taskCopy(task('t', 'p', { etag: '1' }), { parent_id: null });
    expect(copy).toMatchObject({ list_id: 'L1', section_id: 's0', parent_id: null });
    expect(copy).not.toHaveProperty('id');
    expect(copy).not.toHaveProperty('etag');
  });
});
