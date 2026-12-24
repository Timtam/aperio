import { describe, expect, it } from 'vitest';

import { goesBy, idNow, idsNow, isToBeCreated, lastingKey } from '@aperio/shared';

/** What a surface noted of a new task before its provider named it, and finds
 *  after that (`shared/ownNames.ts`). */

const waiting = { id: 'aperio-new-1', was: 'aperio-new-1' };
const arrived = { id: '7', was: 'aperio-new-1' };
const other = { id: '8', was: null };

describe('a new item before and after its provider named it', () => {
  it('is told from the others by the same key, and found by either name', () => {
    expect([waiting, arrived, other].map(lastingKey)).toEqual([
      'aperio-new-1',
      'aperio-new-1',
      '8',
    ]);
    expect([waiting, arrived, other].map(isToBeCreated)).toEqual([true, false, false]);
    for (const id of ['7', 'aperio-new-1']) expect(goesBy(arrived, id)).toBe(true);
    expect(goesBy(other, 'aperio-new-1')).toBe(false);
    expect(idNow('aperio-new-1', [other, arrived])).toBe('7');
    expect(idNow('8', [other, arrived])).toBe('8');
  });

  it('keeps what was noted of it, such as that it is folded', () => {
    const noted = new Set(['aperio-new-1', '8']);
    expect(idsNow(noted, [arrived, other])).toEqual(new Set(['7', '8']));
    // The same set where nothing has another name by now: a view would draw for ever.
    expect(idsNow(noted, [waiting, other])).toBe(noted);
    const now = new Set(['7']);
    expect(idsNow(now, [arrived, other])).toBe(now);
  });
});
