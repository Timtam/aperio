import { describe, expect, it, vi } from 'vitest';
import { currentUserMemo, installHost, taskActions, type Asker } from '@aperio/shared';

import i18n from '../i18n';
import { Facts, coreError } from '../testing/coreErrors';
import { aTask } from '../testing/items';
import { SURE, askedFor, asksFirst, done, isDone, wentOut } from '../testing/taskActions';
import { refused } from '../testing/removals';

/** What both apps do with a task: the core is asked, and its answer said. */

const TASK = aTask({ id: 't1', title: 'Milch' });

function acting(answer: (payload: unknown) => unknown) {
  const calls: [string, unknown][] = [];
  installHost(async (name, argumentsJson) => {
    const taken: unknown = JSON.parse(argumentsJson);
    calls.push([name, taken]);
    return JSON.stringify({ ok: await answer(taken) });
  });
  const wrote = vi.fn();
  return { actions: taskActions(i18n.getFixedT('de'), 'de', wrote), wrote, calls };
}
const answers = (choice: string | null): Asker => ({
  ask: () => Promise.resolve(choice),
  done: () => {},
});

describe('something done with a task', () => {
  it('says what the core says, and tells what it left to do', async () => {
    const { actions, wrote, calls } = acting(() =>
      done('Fertig.', { stands: 'partly', task: TASK, to_create: ['Brot'] }),
    );
    expect(await actions.press(TASK, 'completed', 'widget')).toEqual({
      said: 'Fertig.',
      stands: 'partly',
      task: TASK,
      toCreate: ['Brot'],
    });
    expect(calls).toEqual([
      [
        'change_task_status',
        { change: { task: TASK, status: 'completed', by: 'widget', today: expect.any(String) } },
      ],
    ]);
    expect(wrote).toHaveBeenCalledTimes(1);
  });

  it('is put in words where the host could not even be asked, and part of it may stand', async () => {
    const { actions, wrote } = acting(() => Promise.reject(coreError(Facts.busy())));
    for (const told of [
      await actions.change(TASK, { change: 'to_backlog' }),
      await actions.remove(TASK, answers('yes')),
    ]) {
      expect(told).toMatchObject({ stands: 'nothing', task: null });
      expect(told?.said).toMatch(/^Der Anbieter ist gerade ausgelastet/);
    }
    expect(wrote).toHaveBeenCalledTimes(2);
  });

  it('goes ahead only with the answer the core waits for', async () => {
    const { actions, wrote, calls } = acting(asksFirst(SURE, isDone('Gelöscht.')));
    expect(await actions.remove(TASK, answers(null))).toBeNull();
    expect(wrote).not.toHaveBeenCalled();
    expect(await actions.remove(TASK, answers('yes'))).toMatchObject({ said: 'Gelöscht.' });
    expect(wrote).toHaveBeenCalledTimes(1);
    expect(calls.map(([, payload]) => askedFor(payload).said)).toEqual([
      { answers: {}, go: false },
      { answers: {}, go: false },
      { answers: { sure: 'yes' }, go: false },
      { answers: { sure: 'yes' }, go: true },
    ]);
  });

  it('says why the core will not have it', async () => {
    const { actions } = acting(() => refused('Diese Liste ist nur zum Lesen.'));
    const told = await actions.remove(TASK, answers('yes'));
    expect(told).toMatchObject({ said: 'Diese Liste ist nur zum Lesen.', stands: 'nothing' });
  });

  it('duplicates it beside itself, on its own', async () => {
    const { actions, calls } = acting(() => isDone('Dupliziert.', { task: TASK }));
    expect(await actions.duplicate(TASK)).toMatchObject({ said: 'Dupliziert.' });
    expect(wentOut(calls, 'copy_task').map(({ copy }) => copy)).toEqual([{ task: TASK }]);
  });

  it('has the person asked for again that it found out', async () => {
    const memo = currentUserMemo(() => Promise.reject(new Error('no answer')));
    const told = vi.fn();
    memo.subscribe(told);
    await memo.forList('L1');
    await acting(() => done('Fertig.')).actions.press(TASK);
    expect(told).not.toHaveBeenCalled();
    await acting(() => done('Fertig.', { person_found: true })).actions.press(TASK);
    expect(told.mock.calls).toEqual([['L1']]);
  });
});
