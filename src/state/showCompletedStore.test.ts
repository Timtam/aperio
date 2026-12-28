import { describe, expect, it, vi } from 'vitest';

import { showCompletedStore } from '@aperio/shared';

const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

function store(saved: string | null | Error) {
  const read = vi.fn(() =>
    saved instanceof Error ? Promise.reject(saved) : Promise.resolve(saved),
  );
  const write = vi.fn(() => Promise.resolve());
  return { read, write, store: showCompletedStore(read, write) };
}

describe('which lists keep their completed tasks in the calendar', () => {
  it('is read once, told to everybody and not written back', async () => {
    const { read, write, store: lists } = store('{"a":true}');
    const [first, second] = [vi.fn(), vi.fn()];
    lists.subscribe(first);
    const stop = lists.subscribe(second);
    await settled();
    expect(first.mock.calls).toEqual([[{ a: true }]]);
    expect(second.mock.calls).toEqual([[{ a: true }]]);
    stop();
    lists.subscribe(vi.fn());
    lists.toggle('b');
    expect(read).toHaveBeenCalledTimes(1);
    expect(first).toHaveBeenLastCalledWith({ a: true, b: true });
    expect(second).toHaveBeenCalledTimes(1);
    expect(write.mock.calls).toEqual([['tasks.showCompletedInCalendar', '{"a":true,"b":true}']]);
  });

  it('keeps only the lists that show them', async () => {
    const { write, store: lists } = store('{"a":true}');
    lists.subscribe(vi.fn());
    await settled();
    lists.toggle('a');
    expect(lists.current()).toEqual({});
    expect(write).toHaveBeenLastCalledWith('tasks.showCompletedInCalendar', '{}');
  });

  it.each([new Error('unreachable'), 'no json', '[true]', null])(
    'hides them everywhere where it cannot be read: %s',
    async (saved) => {
      const { write, store: lists } = store(saved);
      const heard = vi.fn();
      lists.subscribe(heard);
      await settled();
      expect(heard.mock.calls).toEqual([[{}]]);
      expect(write).not.toHaveBeenCalled();
    },
  );
});
