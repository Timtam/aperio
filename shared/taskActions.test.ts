import { describe, expect, it } from 'vitest';
import { installHost, taskActions, type Asker } from './index';

import i18n from './testing/i18n';
import { Facts, coreError } from './testing/coreErrors';
import { aTask } from './testing/items';
import { SURE, askedFor, asksFirst, done, isDone, wentOut } from './testing/taskActions';
import { refused } from './testing/removals';

/** What both apps do with a task: the core is asked, and its answer said. */

const TASK = aTask({ id: 't1', title: 'Milch' });

function acting(answer: (payload: unknown) => unknown) {
  const calls: [string, unknown][] = [];
  installHost(async (name, argumentsJson) => {
    const taken: unknown = JSON.parse(argumentsJson);
    calls.push([name, taken]);
    return JSON.stringify({ ok: await answer(taken) });
  });
  return { actions: taskActions(i18n.getFixedT('de'), 'de'), calls };
}
const answers = (choice: string | null): Asker => ({
  ask: () => Promise.resolve(choice),
  done: () => {},
});

describe('something done with a task', () => {
  it('says what the core says, and tells what it left to do', async () => {
    const { actions, calls } = acting(() =>
      done('Fertig.', { stands: 'partly', task: TASK, to_create: ['Brot'] }),
    );
    expect(await actions.press(TASK, 'completed', { by: 'widget', request: 'tick' })).toEqual({
      said: 'Fertig.',
      stands: 'partly',
      task: TASK,
      toCreate: ['Brot'],
    });
    expect(calls).toEqual([
      [
        'change_task_status',
        {
          change: {
            task: TASK,
            status: 'completed',
            by: 'widget',
            request: 'tick',
            today: expect.any(String),
          },
        },
      ],
    ]);
  });

  it('is put in words where the host could not even be asked, and part of it may stand', async () => {
    const { actions } = acting(() => Promise.reject(coreError(Facts.busy())));
    for (const told of [
      await actions.change(TASK, { change: 'to_backlog' }),
      await actions.remove(TASK, answers('yes')),
    ]) {
      expect(told).toMatchObject({ stands: 'nothing', task: null });
      expect(told?.said).toMatch(/^Der Anbieter ist gerade ausgelastet/);
    }
  });

  it('goes ahead only with the answer the core waits for', async () => {
    const { actions, calls } = acting(asksFirst(SURE, isDone('Gelöscht.')));
    expect(await actions.remove(TASK, answers(null))).toBeNull();
    expect(await actions.remove(TASK, answers('yes'))).toMatchObject({ said: 'Gelöscht.' });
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
});
