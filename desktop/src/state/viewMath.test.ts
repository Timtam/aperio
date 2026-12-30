import { describe, expect, it } from 'vitest';
import { today, turned, VIEWS } from './viewMath';

const REF = new Date(2026, 4, 19);

describe('the desktop views', () => {
  it('page by what each of them shows, the tasks by a month', () => {
    const day = (view: (typeof VIEWS)[number], back: boolean) => turned(view, REF, back);
    expect(day('day', true)).toEqual(new Date(2026, 4, 18));
    expect(day('day', false)).toEqual(new Date(2026, 4, 20));
    expect(day('week', false)).toEqual(new Date(2026, 4, 26));
    expect(day('month', false)).toEqual(new Date(2026, 5, 19));
    expect(day('year', false)).toEqual(new Date(2027, 4, 19));
    expect(day('agenda', false)).toEqual(new Date(2026, 5, 19));
    expect(day('tasks', true)).toEqual(new Date(2026, 3, 19));
  });

  it('do not page the contacts', () => {
    expect(turned('contacts', REF, false)).toBe(REF);
  });

  it('today() returns midnight today', () => {
    const t = today();
    expect([t.getHours(), t.getMinutes(), t.getSeconds(), t.getMilliseconds()]).toEqual([
      0, 0, 0, 0,
    ]);
  });
});
