import { describe, expect, it } from 'vitest';

import { fromBackend, nextTaskOccurrence } from '@aperio/shared';

import contract from '../../crates/cal-core/tests/fixtures/taskOccurrences.json';
import type { TaskRecurrence } from '../api/types';

/**
 * When a repeating task comes next, one step of its walk, through this surface's door into the
 * core. The core's own contract test reads the same file, and which days its turns fall on as
 * well.
 *
 * What stays out, and why, is written in the fixture's `notInThisTable`.
 */
describe('taskOccurrences contract', () => {
  // Anti-silence: named rows, not a count. Each is the one case a whole rule
  // turns on; a fixture that lost it would pass for the wrong reason.
  it('still carries the rows the rules turn on', () => {
    const next = new Set(contract.next.map((c) => c.name));
    expect(next).toContain('past-an-until-end-is-null');
    expect(next).toContain('all-invalid-fixed-dates-fall-back-to-the-frequency');
  });

  for (const { name, input, expect: comes, note } of contract.next) {
    it(`next: ${name}`, () => {
      const rule = fromBackend(input.rule as TaskRecurrence | null);
      expect(nextTaskOccurrence(input.scheduled, rule), note).toEqual(comes);
    });
  }
});
