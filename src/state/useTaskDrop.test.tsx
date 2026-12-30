import { act, render } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { FamilyTarget, Task } from '@aperio/shared';

import '../api/host';
import { aTask } from '@aperio/shared/testing/items';
import { askedFor, isDone } from '@aperio/shared/testing/taskActions';
import { useTaskDrop } from './useTaskDrop';

const invoke = vi.hoisted(() => vi.fn<[string, unknown?], Promise<unknown>>());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
const announced = vi.hoisted(() => vi.fn());
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announced }));
vi.mock('./dialogStateContext', () => ({ useDialogState: () => ({ invalidateData: () => {} }) }));

type Drop = ReturnType<typeof useTaskDrop>['drop'];
function View({ taken }: { taken: (drop: Drop) => void }) {
  const { drop, questionDialog } = useTaskDrop();
  taken(drop);
  return <>{questionDialog}</>;
}

/** Two places tasks are dropped on, with a queue each. */
function twoViews(): [Drop, Drop] {
  const drops: Drop[] = [];
  render(
    <>
      <View taken={(drop) => (drops[0] = drop)} />
      <View taken={(drop) => (drops[1] = drop)} />
    </>,
  );
  return [drops[0]!, drops[1]!];
}

const MILK = aTask({ id: '42', list_id: 'home', title: 'Milch' });
const at = (list_id: string, section_id: string | null = null): FamilyTarget => ({
  list_id,
  section_id,
});

/** Does it, and waits until nothing comes of it any more. */
const settled = (doing: () => void) =>
  act(async () => {
    doing();
    await new Promise((resolve) => setTimeout(resolve, 0));
  });

/** The moves that were asked for, each with the way to end it. */
let moves: { task: Task; target: FamilyTarget; end: (answer: unknown) => Promise<void> }[];
beforeEach(() => {
  moves = [];
  announced.mockClear();
  invoke.mockImplementation((_, payload) => {
    const { task, target } = askedFor(payload).family;
    return new Promise((resolve) => {
      moves.push({ task, target, end: (answer) => settled(() => resolve(answer)) });
    });
  });
});
/** The task as a move leaves it: another list gives it another id. */
const there = (id: string, target: FamilyTarget) =>
  isDone('Verschoben.', { task: { ...MILK, id, ...target } });

describe('a dropped task', () => {
  it('goes where it was dropped last, from where the move before has left it', async () => {
    const [here, elsewhere] = twoViews();
    await settled(() => here(MILK, at('work', 'first')));
    await settled(() => here(MILK, at('work', 'second')));
    await settled(() => elsewhere(MILK, at('home')));
    expect(moves).toHaveLength(1);
    await moves[0]!.end(there('7', at('work', 'first')));
    expect(moves).toHaveLength(2);
    expect(moves[1]).toMatchObject({
      task: { id: '7', section_id: 'first' },
      target: at('work', 'second'),
    });
    await moves[1]!.end(there('7', at('work', 'second')));
    // Back in the list it was dragged from.
    expect(moves[2]).toMatchObject({ task: { id: '7', list_id: 'work' }, target: at('home') });
    await moves[2]!.end(there('43', at('home')));
    expect(announced).toHaveBeenCalledTimes(3);
  });

  it('is moved once where it is dropped on the same place again', async () => {
    const [here] = twoViews();
    await settled(() => here(MILK, at('work')));
    await settled(() => here(MILK, at('work')));
    await moves[0]!.end(there('7', at('work')));
    expect(moves).toHaveLength(1);
    // Once that is over, a drop is a drop.
    await settled(() => here(MILK, at('work')));
    expect(moves).toHaveLength(2);
    await moves[1]!.end(there('8', at('work')));
  });

  it('stays where it is after a move that failed, and there is nothing to bring back', async () => {
    const [here, elsewhere] = twoViews();
    await settled(() => here(MILK, at('work')));
    await settled(() => elsewhere(MILK, at('home')));
    await moves[0]!.end(isDone('Das hat nicht geklappt.', { stands: 'nothing' }));
    expect(moves).toHaveLength(1);
    expect(announced.mock.calls).toEqual([['Das hat nicht geklappt.']]);
  });

  it('is not mixed up with one of another server that has the same number', async () => {
    const [here] = twoViews();
    await settled(() => here(MILK, at('work')));
    await settled(() => here({ ...MILK, list_id: 'club' }, at('work')));
    await moves[0]!.end(there('7', at('work')));
    expect(moves[1]).toMatchObject({ task: { id: '42', list_id: 'club' } });
    await moves[1]!.end(there('8', at('work')));
  });
});
