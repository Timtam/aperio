// The clock a series repeats on — the shell around
// `cal_core::series_clock`.
//
// A series repeats on the wall clock of the zone it stores, or on UTC. Which
// stored names count as a zone is a rule, and it lives in the core: a name
// tzdata knows, in any ASCII case and untrimmed, that is not one of the eighteen
// names tzdata gives UTC. Everything else — no zone, `Etc/UTC`, `GMT`, a Windows
// name, an offset such as `+05:30` — repeats on UTC, in the views and in the
// reminders alike.

import { coreRule } from './core';

/**
 * The zone a series repeats on, as the series stores it, or `null` when it
 * repeats on UTC: no zone, a UTC name, or a name tzdata does not know.
 */
export function seriesClockZone(tzid: string | null | undefined): string | null {
  return coreRule('series_clock_zone', tzid ?? null);
}

/**
 * The zone a tzdata name resolves to, in tzdata's spelling — `Asia/Calcutta`
 * is `Asia/Kolkata`, `UTC` is `Etc/UTC` — or `null` for a name tzdata does not
 * know. ASCII case is ignored; nothing is trimmed.
 */
export function canonicalZone(name: string): string | null {
  return coreRule('canonical_zone', name);
}
