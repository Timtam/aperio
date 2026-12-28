import { describe, expect, it } from 'vitest';
import { inOrder } from '@aperio/shared';

describe('inOrder', () => {
  it('starts one only once the one before is over, also where that failed', async () => {
    const run = inOrder();
    const seen: string[] = [];
    let fail: (err: Error) => void = () => {};
    const first = run(() => {
      seen.push('first');
      return new Promise<void>((_, reject) => {
        fail = reject;
      });
    });
    const second = run(async () => {
      seen.push('second');
      return 2;
    });
    await Promise.resolve();
    await Promise.resolve();
    expect(seen).toEqual(['first']);
    fail(new Error('no'));
    await expect(first).rejects.toThrow('no');
    await expect(second).resolves.toBe(2);
    expect(seen).toEqual(['first', 'second']);
  });
});
