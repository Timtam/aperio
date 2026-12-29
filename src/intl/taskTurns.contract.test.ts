import { describe, expect, it } from 'vitest';

import contract from '../../crates/cal-core/tests/fixtures/taskOccurrences.json';
import type { Task } from '../api/types';
import {
  answerMove,
  answerNext,
  type MoveInput,
  type NextInput,
} from './taskTurns.contractSupport';

/**
 * Two questions about a repeating task, through this surface's door into the core:
 * `nextTaskOccurrence` is one step of its walk; `occurrenceMoveTarget` says what "move to
 * this day" can be on a source that owns the date. The core's own contract test reads the
 * same file, and which days its turns fall on as well.
 *
 * What stays out, and why, is written in the fixture's `notInThisTable`.
 */
describe('taskOccurrences contract', () => {
  const base = contract.baseTask as Task;

  // Anti-silence: named rows, not a count. Each is the one case a whole rule
  // turns on; a fixture that lost it would pass for the wrong reason.
  it('still carries the rows the rules turn on', () => {
    const next = new Set(contract.next.map((c) => c.name));
    expect(next).toContain('past-an-until-end-is-null');
    expect(next).toContain('all-invalid-fixed-dates-fall-back-to-the-frequency');
    const move = new Set(contract.move.map((c) => c.name));
    expect(move).toContain('advances-the-series-where-the-source-owns-the-date');
    expect(move).toContain('an-ended-series-keeps-the-requested-day');
  });

  for (const c of contract.next) {
    it(`next: ${c.name}`, () => {
      expect(answerNext(c.input as NextInput), c.note).toEqual(c.expect);
    });
  }

  for (const c of contract.move) {
    it(`move: ${c.name}`, () => {
      expect(answerMove(c.input as MoveInput, base), c.note).toEqual(c.expect);
    });
  }
});
