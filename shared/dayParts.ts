// The parts a repeat rule takes from the day a series starts on — the shell
// around `cal_core::day_parts`.
//
// A rule without BYDAY, BYMONTHDAY or BYMONTH repeats on the weekday, the day
// of the month and the month of its start, and the repeat controls offer "the
// 24th", "the fourth Tuesday" and, in a month's last seven days, "the last
// Tuesday". The controls read those off a `Date` on the device's clock; the
// core reads them off the day key the form holds, whichever clock its fields
// stand on (DESIGN-series-time-zone.md, stage 8). This file only asks.
//
// Pinned by `crates/cal-core/tests/fixtures/dayParts.json`, computed with
// Python's datetime; `dayParts.contract.test.ts` replays it through this module,
// and the core and the phone's bridge read the same file.

import { coreRule } from './core';
import type { DayParts } from './generated/DayParts';

export type { DayParts };

/** The parts of the day `dayKey` (`YYYY-MM-DD`) names, or `null` for a key
 *  that names none (empty, `2026-02-30`): the core answers that as a value,
 *  so a form whose date field is being typed does not throw while it
 *  renders, and anything that does throw is a fault of the binding and loud. */
export function dayParts(dayKey: string): DayParts | null {
  return coreRule('day_parts', dayKey);
}
