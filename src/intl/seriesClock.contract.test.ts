import { describe, expect, it } from 'vitest';

import contract from '../../crates/cal-core/tests/fixtures/seriesClock.json';
import slotContract from '../../crates/cal-core/tests/fixtures/movedSlots.json';
import { canonicalZone, movedSlots, seriesClockZone, type SlotMoveQuestion } from '@aperio/shared';

interface ClockRow {
  tzid: string | null;
  zone: string | null;
  note: string;
}

interface CanonicalRow {
  name: string;
  canonical: string | null;
  note: string;
}

const clockRows = contract.seriesClockZone as ClockRow[];
const canonicalRows = contract.canonicalZone as CanonicalRow[];

/**
 * Which stored zone names a series repeats on, through the real WebAssembly
 * module and the shared shell — the path every view takes. The core reads the
 * same rows in `crates/cal-core/src/series_clock.rs`.
 */
describe('seriesClock contract (WebAssembly module and shared shell)', () => {
  // Anti-silence: named rows, not a count.
  it('still carries the rows the rule turns on', () => {
    const tzids = new Set(clockRows.map((r) => r.tzid));
    for (const tzid of [
      null,
      'etc/utc',
      'GMT+0',
      ' UTC',
      'Etc/Unıversal',
      'Asia/Calcutta',
      'Europe/Oslo',
      'Etc/GMT+8',
      '+05:30',
      'europe/berlin',
    ]) {
      expect(tzids, `table lost ${JSON.stringify(tzid)}`).toContain(tzid);
    }
    const names = new Set(canonicalRows.map((r) => r.name));
    for (const name of ['asia/calcutta', 'Europe/Oslo', 'Etc/GMT+8', 'UTC', 'Etc/Unıversal', '']) {
      expect(names, `table lost ${JSON.stringify(name)}`).toContain(name);
    }
  });

  for (const row of clockRows) {
    it(`seriesClockZone(${JSON.stringify(row.tzid)})`, () => {
      expect(seriesClockZone(row.tzid), row.note).toBe(row.zone);
    });
  }

  for (const row of canonicalRows) {
    it(`canonicalZone(${JSON.stringify(row.name)})`, () => {
      expect(canonicalZone(row.name), row.note).toBe(row.canonical);
    });
  }

  it('reads an absent zone as no zone', () => {
    expect(seriesClockZone(undefined)).toBeNull();
  });

});

/**
 * Where a series' changed occurrences stand on its new clock (stage 13, 95a),
 * pinned by `crates/cal-core/tests/fixtures/movedSlots.json`: every row through
 * the real WebAssembly door. The core and the phone's door read the same file;
 * `seriesClockChange.contract.test.ts` replays the clock-change answers, with
 * the `movedMinutes` these slots move by.
 */
describe('movedSlots contract (WebAssembly door and shared shell)', () => {
  // Anti-silence: the rows the rule turns on, by name.
  it('still carries the rows the rule turns on', () => {
    const names = new Set(slotContract.rows.map((row) => row.name));
    for (const needed of [
      'as-now-in-the-other-half-year',
      'lost-berlin-zone-monday-rule-as-the-rule-says',
      'every-other-week',
      'a-slot-that-names-no-occurrence',
      'a-slot-after-the-end',
      'a-slot-moved-into-the-spring-gap',
      'a-start-that-names-no-instant',
    ]) {
      expect(names, `fixture lost ${needed}`).toContain(needed);
    }
  });

  for (const row of slotContract.rows) {
    it(`moves ${row.name}`, () => {
      expect(movedSlots(row.question as SlotMoveQuestion), row.note).toEqual(row.expect);
    });
  }
});
