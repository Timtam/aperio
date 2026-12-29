import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { waitingWhenSlow } from '@aperio/shared';

describe('waitingWhenSlow', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  const waiting = (opens = true) => {
    const log: string[] = [];
    const show = () => {
      log.push('show');
      return opens;
    };
    // Gone a moment after it is told to go, as a dialog is.
    const hide = async () => {
      await new Promise((resolve) => setTimeout(resolve, 10));
      log.push('gone');
    };
    return { log, wait: { show, hide } };
  };

  it('shows the wait for a slow read only, and is rid of it before it answers', async () => {
    const { log, wait } = waiting();
    expect(await waitingWhenSlow(() => Promise.resolve(1), wait)).toBe(1);
    await vi.advanceTimersByTimeAsync(5000);
    expect(log).toEqual([]);
    let done: (value: number) => void = () => {};
    const read = () => new Promise<number>((resolve) => (done = resolve));
    const slow = waitingWhenSlow(read, wait).then((value) => log.push(`answer ${value}`));
    await vi.advanceTimersByTimeAsync(299);
    expect(log).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(log).toEqual(['show']);
    done(2);
    await vi.advanceTimersByTimeAsync(10);
    await slow;
    expect(log).toEqual(['show', 'gone', 'answer 2']);
  });

  it('takes the wait away after a read that failed too, and only its own', async () => {
    const failing = () =>
      new Promise((_resolve, reject) => setTimeout(() => reject(new Error('x')), 1000));
    for (const [opens, expected] of [
      [true, ['show', 'gone']],
      // It opened none: another dialog is up.
      [false, ['show']],
    ] as const) {
      const { log, wait } = waiting(opens);
      const failed = expect(waitingWhenSlow(failing, wait)).rejects.toThrow('x');
      await vi.advanceTimersByTimeAsync(1010);
      await failed;
      expect(log).toEqual(expected);
    }
  });

  it('leaves the wait to say why, where the surface says it there', async () => {
    const fail = (after: number) => () =>
      new Promise((_resolve, reject) => setTimeout(() => reject(new Error('x')), after));
    for (const [after, opens, expected, thrown] of [
      [1000, true, ['show', 'said x'], 'said'],
      [1000, false, ['show'], 'x'],
      // Over before anything was shown.
      [100, true, [], 'x'],
    ] as const) {
      const { log, wait } = waiting(opens);
      const saying = {
        ...wait,
        failed: (err: unknown) => {
          log.push(`said ${(err as Error).message}`);
          return new Error('said');
        },
      };
      const failed = expect(waitingWhenSlow(fail(after), saying)).rejects.toThrow(thrown);
      await vi.advanceTimersByTimeAsync(1010);
      await failed;
      expect(log).toEqual(expected);
    }
  });
});
