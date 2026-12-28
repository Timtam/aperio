// The clock a series repeats on — the shell around
// `cal_core::series_clock`.
//
// A series repeats on the wall clock of the zone it stores, or on UTC. Which
// stored names count as a zone is a rule, and it lives in the core: a name
// tzdata knows, in any ASCII case and untrimmed, that is not one of the eighteen
// names tzdata gives UTC. Everything else — no zone, `Etc/UTC`, `GMT`, a Windows
// name, an offset such as `+05:30` — repeats on UTC, in the views and in the
// reminders alike. Whether THIS device's clock library can then use an accepted
// zone is the shell's own check, after the rule (`expansionZone` in
// recurrence.ts).
//
// Choosing another zone for a series is a rule too (stage 9,
// `cal_core::series_clock_change`): whether the editors ask which days to
// keep (15a, 24a), and the two answers, written or refused with a reason.
// Each written answer says how far its occurrences move, and the slots of the
// series' changed occurrences move by that much (stage 13,
// `cal_core::moved_slots`).

import { coreRule } from './core';
import type { ClockChangeQuestion } from './generated/ClockChangeQuestion';
import type { ExpansionClock } from './generated/ExpansionClock';
import type { SeriesClockChange } from './generated/SeriesClockChange';
import type { SlotMove } from './generated/SlotMove';
import type { SlotMoveQuestion } from './generated/SlotMoveQuestion';

export type { ClockChangeAnswer } from './generated/ClockChangeAnswer';
export type { ClockChangeRefusal } from './generated/ClockChangeRefusal';
export type { ExpansionClock } from './generated/ExpansionClock';
export type { RuleFit } from './generated/RuleFit';
export type { ClockChangeQuestion, SeriesClockChange, SlotMove, SlotMoveQuestion };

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

/**
 * Which clock a series' rule is read on: an all-day series repeats on the
 * CALENDAR DAYS of the device, whatever zone it carries (decision 48a), a
 * series with a zone on that zone's wall clock, everything else on UTC.
 *
 * Which zone the device is in is not the core's business — it reads no clock —
 * so the caller supplies it (`localTimeZone()` in `recurrence.ts`).
 */
export function expansionClock(
  allDay: boolean,
  tzid: string | null | undefined,
): ExpansionClock {
  return coreRule('expansion_clock', allDay, tzid ?? null);
}

/**
 * What choosing `toTzid` (or UTC for `null`) for a series stored on `fromTzid`
 * writes: whether the editors ask which days to keep, the start's day on both
 * clocks, which of them the rule's days fit, and the two answers, "as they
 * fall now" and "as the rule says", each written or refused with a reason
 * (DESIGN-series-time-zone.md, "Die Wochentag-Frage"). `null` for a start
 * that names no instant. A binding that throws is at fault and stays loud.
 */
export function seriesClockChange(question: ClockChangeQuestion): SeriesClockChange | null {
  return coreRule('series_clock_change', question);
}

/**
 * Where the changed occurrences (their `RECURRENCE-ID` slots) of a series
 * moved onto a new clock now stand: each slot that names an occurrence on the
 * old clock moves by `movedMinutes` in wall time on the new one, placed as the
 * expanders place it (95a). Slots that name no occurrence, or that do not
 * move, are left out. `null` for a start that names no instant. A binding
 * that throws is at fault and stays loud.
 */
export function movedSlots(question: SlotMoveQuestion): SlotMove[] | null {
  return coreRule('moved_slots', question);
}
