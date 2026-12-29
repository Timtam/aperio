import { describe, expect, it } from 'vitest';

import { isImportantPriority, normalPriority, type TaskPriority } from '@aperio/shared';

/**
 * The priority rules, exercised through the door the desktop actually uses.
 *
 * This replaces `coreRules.parity.test.ts`, which asked "does the Rust answer
 * what the TypeScript answers?" — the right question while both existed. There
 * is one implementation now (`cal_core::task_priority`), so that test would
 * have compared Rust against Rust and passed for the wrong reason. Deleting it
 * rather than letting it stand was the point of the move.
 *
 * `src/test-setup.ts` installs the real WebAssembly module, so every assertion
 * here runs the core. The expected values are SPELLED OUT
 * rather than computed, so a change to the Rust rule shows up here as a failing
 * number and not as two sides agreeing on something new.
 *
 * Which band a priority sorts into is asked by the core alone
 * (`cal_core::priority_rank`).
 */
describe('the priority rules come from the core', () => {
  const ALL: TaskPriority[] = ['high', 'medium', 'low'];

  it('calls only the top priority important', () => {
    expect(ALL.map(isImportantPriority)).toEqual([true, false, false]);
  });

  it('keeps what the task already had when important is cleared', () => {
    // The whole point of the rule: unchecking must not silently promote `low`
    // to `medium`. The two look identical in the two-level system and
    // different in the three-level one the user may switch back to.
    expect(normalPriority('low')).toBe('low');
    expect(normalPriority('medium')).toBe('medium');
    expect(normalPriority('high')).toBe('medium');
    expect(normalPriority(null)).toBe('medium');
    expect(normalPriority(undefined)).toBe('medium');
  });
});
