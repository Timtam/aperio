import { describe, expect, it } from 'vitest';

import contract from '../../crates/cal-core/tests/fixtures/taskAssignment.json';
import {
  answerClamp,
  answerMode,
  type ClampInput,
  type ModeInput,
} from './taskAssignment.contractSupport';

/**
 * The assignment rules, through this surface's door into the core.
 *
 * `taskAssignmentMode` says how many people a list can hold on one task;
 * `clampAssignees` trims a list to that. Both surfaces ask `cal-core` when a
 * task is edited. This file replays every case through the door — the core's
 * own contract test reads the same file, and the fixture's `selfAssign` rows
 * besides: who holds a task after a status change is asked in the core alone.
 *
 * What stays out, and why, is written in the fixture's `notInThisTable`.
 */
describe('taskAssignment contract', () => {
  // Anti-silence: named rows, not a count. Each is the one case a whole rule
  // turns on; a fixture that lost it would pass for the wrong reason.
  it('still carries the rows the rules turn on', () => {
    const mode = new Set(contract.mode.map((c) => c.name));
    expect(mode).toContain('a-capabilities-block-without-the-field-cannot-assign');
    const clamp = new Set(contract.clamp.map((c) => c.name));
    expect(clamp).toContain('single-keeps-the-first');
    expect(clamp).toContain('none-never-empties-what-it-cannot-show');
  });

  for (const c of contract.mode) {
    it(`mode: ${c.name}`, () => {
      expect(answerMode(c.input as ModeInput), c.note).toEqual(c.expect);
    });
  }

  for (const c of contract.clamp) {
    it(`clamp: ${c.name}`, () => {
      expect(answerClamp(c.input as ClampInput), c.note).toEqual(c.expect);
    });
  }
});
