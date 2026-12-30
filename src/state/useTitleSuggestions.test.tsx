import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import '../api/host';
import type { Task } from '../api/types';
import { offered } from '@aperio/shared/testing/earlier';
import { aTask } from '@aperio/shared/testing/items';
import { useTitleSuggestions } from './useTitleSuggestions';

/** The answers of the host, for a test to give in its own order. */
const HOST = vi.hoisted(() => ({
  invoke: vi.fn<[string, unknown?], Promise<unknown>>(),
  answers: [] as { taken: unknown; resolve: (offers: unknown) => void; reject: () => void }[],
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: HOST.invoke }));

beforeEach(() => {
  vi.useFakeTimers();
  HOST.answers = [];
  HOST.invoke.mockImplementation((command, taken) => {
    if (command !== 'earlier_tasks') return Promise.resolve(null);
    return new Promise((resolve, reject) => HOST.answers.push({ taken, resolve, reject }));
  });
});
afterEach(() => {
  vi.useRealTimers();
});

const pause = () => act(() => vi.advanceTimersByTimeAsync(200));
const answer = (at: number, tasks: Task[]) =>
  act(async () => HOST.answers[at].resolve(offered(tasks)));

function typing(first: string, isNew = true) {
  const view = renderHook(
    ({ title, isNew }) => useTitleSuggestions(title, 'tasks', isNew).map(({ item }) => item.id),
    { initialProps: { title: first, isNew } },
  );
  return { view, type: (title: string) => view.rerender({ title, isNew }) };
}

describe('the offers under a title', () => {
  it('asks once for a burst of letters', async () => {
    const { view, type } = typing('e');
    type('ei');
    type('ein');
    expect(HOST.answers).toHaveLength(0);
    await pause();
    expect(HOST.answers.map(({ taken }) => taken)).toEqual([{ title: 'ein' }]);
    await answer(0, [aTask({ id: 't1', title: 'Einkaufen' })]);
    expect(view.result.current).toEqual(['t1']);
  });

  it('never shows the answer to an older question', async () => {
    const { view, type } = typing('ein');
    await pause();
    type('einl');
    await pause();
    await answer(1, [aTask({ id: 'new', title: 'Einladung' })]);
    await answer(0, [aTask({ id: 'old', title: 'Einladung' })]);
    expect(view.result.current).toEqual(['new']);
  });

  it('lets go at once of what no longer fits, and others take its place', async () => {
    const { view, type } = typing('ein');
    await pause();
    const titles = [1, 2, 3, 4, 5, 6].map((n) => `Einkauf ${n}`);
    const found = [...titles, 'Freunde einladen', 'Einladung'];
    await answer(0, found.map((title) => aTask({ id: title, title })));
    expect(view.result.current).toEqual(titles);
    type('einl');
    expect(view.result.current).toEqual(['Freunde einladen', 'Einladung']);
    type('eins');
    expect(view.result.current).toEqual([]);
  });

  it('shows none for an empty title, after a search that failed, and for an item that exists', async () => {
    const { view, type } = typing('ein');
    await pause();
    await answer(0, [aTask({ id: 't1', title: 'Einkaufen' })]);
    type(' ');
    expect(view.result.current).toEqual([]);
    type('ein');
    await pause();
    await answer(1, [aTask({ id: 't1', title: 'Einkaufen' })]);
    type('eink');
    await pause();
    await act(async () => HOST.answers[2].reject());
    expect(view.result.current).toEqual([]);

    typing('ein', false);
    await pause();
    expect(HOST.answers).toHaveLength(3);
  });
});
