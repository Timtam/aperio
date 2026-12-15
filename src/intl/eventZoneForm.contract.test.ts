import { describe, expect, it } from 'vitest';

import contract from '../../crates/cal-core/tests/fixtures/eventZoneForm.json';
import { eventZoneFormJson } from '../wasm/coreRules';

/**
 * The zone part of an event's form (steps 2d and 2e-1 of
 * DESIGN-event-time-zone.md; a row going into a calendar, 3.3; the zones a
 * copy takes when a change is carried to it, 3.6, and one occurrence of a
 * series copy, 3.8a), pinned by
 * `crates/cal-core/tests/fixtures/eventZoneForm.json`: every row through the
 * real WebAssembly module. The core and the phone's bridge read the same
 * file. `shared/eventZoneForm.ts` asks the door (2e-2), the editors from 2f.
 */
describe('eventZoneForm contract', () => {
  // Anti-silence: the rows the rules turn on, by name.
  it('still carries the rows the rules turn on', () => {
    const names = new Set(contract.rows.map((row) => row.name));
    for (const needed of [
      'view-a-series-on-a-zone-the-device-refuses-stands-on-utc-at-both-edges',
      'save-a-moved-tail-the-calendar-cannot-keep-is-refused',
      'choose-at-the-tail-asks-from-the-series-zone',
      'switch-from-the-whole-series-to-its-tail-drops-the-answer',
      'choose-at-the-end-of-a-linked-stored-series-asks',
      'switch-the-whole-series-after-an-occurrence-pick-goes-through',
      'save-after-a-switch-asks-the-series-clock-change',
      'keep-rule-zone-puts-the-start-back-untouched',
      'an-instant-that-is-not-rfc-3339-answers-null',
      'into-calendar-a-zone-the-list-lacks-is-refused',
      'onto-copy-a-single-takes-both-zones',
      'onto-copy-a-series-copy-of-a-single-is-refused-k4',
      'onto-copy-a-copy-turning-timed-takes-both-zones-t10',
      'onto-copy-a-linked-end-goes-with-its-start',
      'onto-copy-a-single-copy-of-a-new-series-is-refused-k4',
      'onto-copy-an-occurrence-in-place-takes-its-zones-k5',
      'onto-copy-an-occurrence-carved-out-is-refused-k9',
      'onto-copy-a-single-turning-timed-takes-a-new-events-zone-k12',
      'onto-copy-an-occurrence-carrying-its-series-rule-is-a-single',
      'onto-copy-a-single-turning-timed-with-a-series-takes-a-new-events-zone-k4-k12',
    ]) {
      expect(names, `fixture lost ${needed}`).toContain(needed);
    }
  });

  for (const row of contract.rows) {
    it(`answers ${row.name}`, () => {
      const answer: unknown = JSON.parse(eventZoneFormJson(JSON.stringify(row.question)));
      expect(answer, row.note).toEqual(row.expect);
    });
  }

  it('throws for JSON that is no question at all', () => {
    expect(() => eventZoneFormJson('not json')).toThrow();
  });
});
