import { describe, expect, it } from 'vitest';

/**
 * The phone's "Zur aktuellen Aufgabe" (`mobile/src/components/jumpFocus.ts`):
 * once the calendar shows the day of the real row, the screen reader's focus
 * goes onto that row (TODO B14, from #310). The phone has no test runner of
 * its own, so its pure rules run here; the focus move and the speech order
 * are checked by ear with VoiceOver and TalkBack.
 */

/** Through a path the type checker does not follow (see
 *  `useDuplicateEvent.phone.test.tsx`). */
const PHONE_JUMP = '../../mobile/src/components/jumpFocus';

type Step = 'wait' | 'focus' | 'giveUp' | 'drop';
interface Jump {
  jumpRowKey(taskId: string, dayKey: string): string;
  JUMP_GIVE_UP_MS: number;
  jumpStep(input: {
    dayKeys: readonly string[];
    targetDay: string;
    rowMounted: boolean;
    settled: boolean;
    ageMs: number;
    arrived?: boolean;
  }): Step;
}
const load = () => import(/* @vite-ignore */ PHONE_JUMP) as Promise<Jump>;

describe('the phone jump to the current task', () => {
  it('keys a row by its task and its day, as the row is keyed', async () => {
    const { jumpRowKey } = await load();
    expect(jumpRowKey('t-1', '2026-11-04')).toBe('t-1@2026-11-04');
  });

  it('waits for the day, then for its rows, then moves the focus', async () => {
    const { jumpStep } = await load();
    const step = (dayKeys: string[], rowMounted: boolean, settled: boolean, ageMs = 0) =>
      jumpStep({ dayKeys, targetDay: '2026-11-04', rowMounted, settled, ageMs });
    // The list still shows the old week.
    expect(step(['2026-11-11'], false, true)).toBe('wait');
    // The day is there, its rows are loading.
    expect(step(['2026-11-04'], false, false)).toBe('wait');
    // The task row stays across windows, but the events still coming would
    // push it out of view after the scroll (review round 1): wait for them.
    expect(step(['2026-11-04'], true, false)).toBe('wait');
    expect(step(['2026-11-04'], true, true)).toBe('focus');
    // Settled without the row (a filter hides it): the sentence alone.
    expect(step(['2026-11-04'], false, true)).toBe('giveUp');
  });

  it('takes a day that never settles as it stands after the give-up time', async () => {
    const { jumpStep, JUMP_GIVE_UP_MS } = await load();
    const late = JUMP_GIVE_UP_MS + 1;
    const step = (rowMounted: boolean, ageMs: number) =>
      jumpStep({ dayKeys: ['2026-11-04'], targetDay: '2026-11-04', rowMounted, settled: false, ageMs });
    expect(step(true, JUMP_GIVE_UP_MS)).toBe('wait');
    expect(step(true, late)).toBe('focus');
    expect(step(false, late)).toBe('giveUp');
  });

  it('lets go without a word when the user paged away from the day before it landed', async () => {
    // Review round 2: the wait for the window's rows is a moment the user
    // can act in; paging on ends the jump, as a move does on the desktop.
    const { jumpStep } = await load();
    const away = { dayKeys: ['2026-11-11'], targetDay: '2026-11-04', rowMounted: false, settled: true, ageMs: 0 };
    expect(jumpStep({ ...away, arrived: true })).toBe('drop');
    expect(jumpStep({ ...away, arrived: false })).toBe('wait');
  });

  it('lets go without a word when the host never got there', async () => {
    const { jumpStep, JUMP_GIVE_UP_MS } = await load();
    expect(
      jumpStep({
        dayKeys: ['2026-11-11'],
        targetDay: '2026-11-04',
        rowMounted: false,
        settled: true,
        ageMs: JUMP_GIVE_UP_MS + 1,
      }),
    ).toBe('drop');
  });
});
