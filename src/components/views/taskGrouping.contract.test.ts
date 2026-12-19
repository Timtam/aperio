import { describe, expect, it } from 'vitest';

import contract from '../../../crates/cal-core/tests/fixtures/taskGrouping.json';
import type { Task } from '../../api/types';
import { isTaskDeferred } from '@aperio/shared';
import { answer, type WireInput } from './taskGrouping.contractSupport';

/**
 * The task-view grouping, through this surface's door into the core.
 *
 * `buildEntries` decides which group a task lands in, in which order, under
 * which header, at what depth, and whether a collapse hides it; both surfaces
 * ask `cal-core` while rendering. This file replays every case in the fixture
 * through the door and compares — the core's own contract test reads the same
 * file.
 *
 * What the fixture pins is the DECISION, not the wording: a header row carries
 * its kind, its count(s) and the ids it points at, never the title. The titles
 * ("Erledigt (3)", "Inbox (2)") are built by the caller from those — which is
 * exactly the split the core needs, because it cannot hold the `t` callback.
 */
describe('taskGrouping contract', () => {
  const base = contract.baseTask as Task;

  // Anti-silence: named rows, not a count. Each is the one case a whole rule
  // turns on; a fixture that lost it would pass for the wrong reason.
  it('still carries the rows the rule turns on', () => {
    const names = new Set(contract.cases.map((c) => c.name));
    for (const needed of [
      'done-split-when-someone-else-owns-one',
      'time-groups-in-order',
      'sections-by-name-not-by-order',
      'parent-cycle-surfaces-instead-of-vanishing',
      'done-falls-back-to-updated-at',
      'two-level-scale-has-two-bands',
      'collapsing-a-list-hides-its-sections-and-tasks',
    ]) {
      expect(names, `fixture lost ${needed}`).toContain(needed);
    }
  });

  for (const c of contract.cases) {
    it(c.name, () => {
      expect(answer(c.input as WireInput, base), c.note).toEqual(c.expect.rows);
    });
  }

  it('isTaskDeferred rows hold', () => {
    for (const row of contract.deferred) {
      expect(
        isTaskDeferred({ ...base, resurface_date: row.resurface_date } as Task, row.today),
        row.note,
      ).toBe(row.deferred);
    }
  });
});
