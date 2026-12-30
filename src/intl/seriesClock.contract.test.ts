import { describe, expect, it } from 'vitest';

import contract from '../../crates/cal-core/tests/fixtures/seriesClock.json';
import { canonicalZone, seriesClockZone } from '@aperio/shared';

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
