import { describe, expect, it, vi } from 'vitest';
import { hostTold, kept } from '@aperio/shared';

/** What the host keeps under a key, as several places show it at once. */

const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

/** A store of numbers over `stored`, and what it read. */
function numbers(stored: Record<string, number>) {
  const read = vi.fn(async (key: string) => {
    if (!(key in stored)) throw new Error('unreadable');
    return stored[key];
  });
  return { store: kept(read), read };
}

/** A promise, and how to end it. */
function open<T>() {
  let resolve = (_: T) => {};
  let reject = (_: Error) => {};
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

describe('what is kept under a key', () => {
  it('is read once for all who show it, and forgotten when nobody does', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const stored: Record<string, number> = { a: 1 };
    const { store, read } = numbers(stored);
    const [first, second] = [vi.fn(), vi.fn()];
    expect(store.look('a')).toEqual({ value: undefined, loading: true });
    const stops = [store.watch(['a', 'gone'], first), store.watch(['a'], second)];
    await settled();
    expect(store.look('a')).toEqual({ value: 1, loading: false });
    expect(store.look('gone')).toEqual({ value: undefined, loading: false });
    expect(read.mock.calls).toEqual([['a'], ['gone']]);
    expect([first.mock.calls.length, second.mock.calls.length]).toEqual([2, 1]);

    // Who watches others as well watches this one still.
    stops[1]();
    stops[0]();
    const stop = store.watch(['a', 'b'], first);
    await settled();
    expect(store.look('a').value).toBe(1);
    expect(read.mock.calls.filter(([key]) => key === 'a')).toHaveLength(1);

    stop();
    await settled();
    expect(store.look('a').loading).toBe(true);
    hostTold({ kind: 'settings', of: [] });
    await settled();
    expect(read.mock.calls.filter(([key]) => key === 'a')).toHaveLength(1);
  });

  it('is read anew when another device changed something', async () => {
    const stored = { a: 1 };
    const { store } = numbers(stored);
    const listener = vi.fn();
    store.watch(['a'], listener);
    await settled();
    const look = store.look('a');
    hostTold({ kind: 'settings', of: ['x'] });
    await settled();
    // The same: nobody draws again.
    expect(store.look('a')).toBe(look);
    expect(listener).toHaveBeenCalledTimes(1);
    stored.a = 2;
    hostTold({ kind: 'settings', of: ['x'] });
    await settled();
    expect(store.look('a').value).toBe(2);
    expect(listener).toHaveBeenCalledTimes(2);
  });

  it('shows a change at once and what is stored at the end', async () => {
    const { store } = numbers({ a: 1 });
    store.watch(['a'], () => {});
    await settled();
    const [slow, quick] = [open<number>(), vi.fn(async () => 30)];
    const both = [
      store.change('a', () => 2, () => slow.promise),
      store.change('a', (now) => now + 1, quick),
    ];
    expect(store.look('a').value).toBe(3);
    // Another device meanwhile: what you changed since stays.
    hostTold({ kind: 'settings', of: [] });
    await settled();
    expect(quick).not.toHaveBeenCalled();
    slow.resolve(20);
    await settled();
    expect(await Promise.all(both)).toEqual([20, 30]);
    // Read after both, as it was asked for after them.
    expect(store.look('a').value).toBe(1);
  });

  it('shows what stands where a change is not stored', async () => {
    const { store } = numbers({ a: 1 });
    store.watch(['a'], () => {});
    await settled();
    const failing = open<number>();
    const change = store.change('a', () => 2, () => failing.promise);
    const refused = expect(change).rejects.toThrow('full');
    expect(store.look('a').value).toBe(2);
    failing.reject(new Error('full'));
    await refused;
    expect(store.look('a').value).toBe(1);
  });

  it('stores what is changed though nobody shows it', async () => {
    const { store } = numbers({ a: 1 });
    const guess = vi.fn(() => 2);
    expect(await store.change('a', guess, async () => 2)).toBe(2);
    expect(guess).not.toHaveBeenCalled();
    expect(store.look('a').loading).toBe(true);
  });
});
