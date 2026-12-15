// The series clock form model — stage 10 of DESIGN-series-time-zone.md.
//
// What stays whoever answers the zones: the zones a calendar stores
// (`calendarZonesOf`), read by every form; what a save writes
// (`savedSeries`), read by every save, and what it moved
// (`seriesZoneChanged`, `zoneMoveOf`), read after it; what an answer of the
// core does to the fields (`applyClockChange`, `nextZoneAnswer`,
// `zoneAppliedSeries`) and what a save reads of the series and of an
// occurrence as the answers leave them (`seriesAsAnswered`,
// `occurrenceAsAnswered`), read by the forms the core answers; and the zones
// of an occurrence as its row has them (`occurrenceZonesToSave`), read by the
// drag moves and the group carry. Which zones a form shows and a save writes
// the core answers (`eventZoneForm.ts`, DESIGN-event-time-zone.md). The
// fields themselves are `clockFields.ts` (stage 8).
//
// Pure: nothing here reads the device or an editor.

import { fieldAt, fieldInstant, type ClockFields } from './clockFields';
import type { PickedZone } from './generated/PickedZone';
import type { SeriesFacts } from './generated/SeriesFacts';
import { seriesZoneOf } from './recurrence';
import { canonicalZone, seriesClockZone, type ClockChangeAnswer } from './seriesClock';

/** The zones the target calendar can store for an event with a time of day,
 *  as the calendar itself says (`Calendar.time_zones`, decision 97a;
 *  DESIGN-event-time-zone.md, T8). */
export type CalendarZones = 'all' | 'none' | string[];

/** The zones a calendar stores (97a), read from the calendar itself (T8);
 *  every zone for a calendar not known (yet), as the list says nothing
 *  against it. Every field of the shape is optional, so a row that names its
 *  zones anywhere else would read as every zone without a word: the test with
 *  an Exchange-like row holds the path. */
export function calendarZonesOf(
  calendar: { time_zones?: CalendarZones } | null | undefined,
): CalendarZones {
  return calendar?.time_zones ?? 'all';
}

/** The zones a save writes on the event: of its start and of its end
 *  (DESIGN-event-time-zone.md, T1). */
export interface EventZones {
  tzid: string | null;
  end_tzid: string | null;
}

const NO_ZONES: EventZones = Object.freeze({ tzid: null, end_tzid: null });

/**
 * The zones a save writes on ONE occurrence of a series, in place or as a
 * single of its own (DESIGN-event-time-zone.md, T9, decision E6; step 4b):
 * the zones of the row it comes from, as read. An expanded occurrence
 * carries its series' (`expandEvent`), a changed one what its calendar read:
 * its own, its series' at Exchange (4e), or none. The names go out as read,
 * never respelled. None where the occurrence is all-day now or was opened
 * all-day: an all-day event has no zone (T2).
 *
 * Read where nothing changes an occurrence's zone: the drag moves, and the
 * group carry where the core's verdict names no zones for the copy
 * (`occurrenceCarryFor`; the carry dialogs until 3.9 read it for every
 * copy), which keep a changed occurrence's own zone rather
 * than write its series' over it. "Nur dieser Termin" writes the core's zones, on
 * the desktop since 2g-2b and on the phone since 2g-3b, with pickers only
 * where the calendar declares `occurrence_zone` (T8, H6).
 */
export function occurrenceZonesToSave(args: {
  row: { tzid?: string | null; end_tzid?: string | null };
  allDay: boolean;
  openedAllDay: boolean;
}): EventZones {
  if (args.allDay || args.openedAllDay) return NO_ZONES;
  return { tzid: args.row.tzid ?? null, end_tzid: args.row.end_tzid ?? null };
}

/** The repeat and the zones a save writes on the event. */
export interface SavedSeries extends EventZones {
  recurrence: { rrule: string; exceptions: string[] } | null;
}

/**
 * The repeat and the zones a save writes: the form's rule, the exceptions it
 * holds, and the zones the core names for the save (`eventZonesToSave`).
 * `exceptions` are the series' stored ones, or the ones a zone change moved
 * (`ClockChangeApplied`).
 */
export function savedSeries(
  rrule: string | null | undefined,
  exceptions: string[] | null | undefined,
  zones: EventZones,
): SavedSeries {
  const { tzid, end_tzid } = zones;
  if (!rrule) return { recurrence: null, tzid, end_tzid };
  return { recurrence: { rrule, exceptions: exceptions ?? [] }, tzid, end_tzid };
}

/** The series after an answer of the core: the fields, and the rule and the
 *  exceptions the editor keeps in its state and saves (`savedSeries`). */
export interface ClockChangeApplied {
  fields: ClockFields;
  rrule: string;
  exceptions: string[];
}

/**
 * The series after an answer of the core: its rule and its exceptions as the
 * answer writes them, and the fields with the answer's start, the end keeping
 * the elapsed time it had (102a). Fields of an answer that kept the start
 * stay as they are. `null` for a refused answer, which changes nothing.
 */
export function applyClockChange(fields: ClockFields, answer: ClockChangeAnswer): ClockChangeApplied | null {
  if (answer.outcome !== 'changed') return null;
  const { rrule, exceptions } = answer;
  const before = fieldInstant(fields.start, fields.startClock);
  const end = fieldInstant(fields.end, fields.endClock);
  if (before.kind !== 'at' || Date.parse(before.at) === Date.parse(answer.start)) {
    return { fields, rrule, exceptions };
  }
  const start = fieldAt(answer.start, fields.startClock);
  if (end.kind !== 'at') return { fields: { ...fields, start }, rrule, exceptions };
  const movedEnd = new Date(Date.parse(end.at) + (Date.parse(answer.start) - Date.parse(before.at)));
  return {
    fields: { ...fields, start, end: fieldAt(movedEnd.toISOString(), fields.endClock) },
    rrule,
    exceptions,
  };
}

/**
 * The zone answers this editing session applied, as one: the start, rule and
 * exceptions of the latest, and how far the occurrences moved in all, in wall
 * minutes (stage 13). A whole-series save measures the edit against it
 * (`zoneAppliedSeries`) and sends the shift, so a provider that keeps a
 * changed occurrence under its slot (CalDAV's `RECURRENCE-ID`) moves that
 * slot with it (95a).
 */
export interface ZoneAnswer {
  start: string;
  rrule: string;
  exceptions: string[];
  movedMinutes: number;
}

/**
 * The session's zone answer after one more (`nextZoneAnswer(null, answer)` for
 * the first). Every answer moves each occurrence by its own wall shift from
 * the clock it was asked on to the one chosen, so two choices move them by
 * the sum: Berlin to New York and on to Tokyo is one move from Berlin to
 * Tokyo.
 */
export function nextZoneAnswer(
  prev: ZoneAnswer | null,
  answer: Extract<ClockChangeAnswer, { outcome: 'changed' }>,
): ZoneAnswer {
  return {
    start: answer.start,
    rrule: answer.rrule,
    exceptions: answer.exceptions,
    movedMinutes: (prev?.movedMinutes ?? 0) + answer.movedMinutes,
  };
}

/** A series as the carry reads it: its times, whether it is all-day, and
 *  its rule with its zone. */
export interface SeriesLike {
  start: string;
  end: string;
  all_day: boolean;
  recurrence?: { rrule: string } | null;
  tzid?: string | null;
  end_tzid?: string | null;
}

/** Whether a row is a series with times of day: the only kind a zone is
 *  carried between (stage 13). */
function timedSeries(row: SeriesLike): boolean {
  return !row.all_day && !!row.recurrence?.rrule;
}

/** The clock a stored zone names, canonically: every UTC name, none, and a
 *  name tzdata does not know are one clock (UTC), and an alias is its zone. */
function clockOf(tzid: string | null | undefined): string | null {
  const zone = seriesClockZone(tzid ?? null);
  return zone === null ? null : (canonicalZone(zone) ?? zone);
}

/**
 * Whether a whole-series save moved a series onto another zone: stored and
 * saved are both series with times of day, and their zones are different
 * clocks. A save that turned the repeat off or made the series all-day is
 * no zone change; the carry offers what it offers without one.
 */
export function seriesZoneChanged(stored: SeriesLike, saved: SeriesLike): boolean {
  return (
    timedSeries(stored) &&
    timedSeries(saved) &&
    clockOf(seriesZoneOf(stored)) !== clockOf(seriesZoneOf(saved))
  );
}

/**
 * How a whole-series save moved a series onto another zone, for the carry to
 * its copies (stage 13, 143a; `cal_core::zone_carry`): the series as stored
 * and as saved (its start's zone and its end's, E7), where the session's
 * zone answers left its start, how far they moved its occurrences, and the
 * saved length where the save changed it.
 */
export interface ZoneMove {
  anchorBefore: SeriesFacts;
  anchorAfter: SeriesFacts;
  appliedStart: string;
  movedMinutes: number;
  newLengthMs: number | null;
}

/**
 * The zone move a whole-series save made, or `null` where it made none the
 * carry can follow: unless the zone changed (`seriesZoneChanged`) and an
 * answer was given. A zone change without an answer is the edge where the
 * core was never asked; the editors offer no carry for it, as before
 * stage 13.
 */
export function zoneMoveOf(
  stored: SeriesLike,
  saved: SeriesLike,
  answer: ZoneAnswer | null,
): ZoneMove | null {
  if (answer === null || !seriesZoneChanged(stored, saved)) return null;
  const facts = (row: SeriesLike): SeriesFacts => ({
    rrule: row.recurrence?.rrule ?? '',
    start: row.start,
    tzid: seriesZoneOf(row),
    // The end's zone, its own value (E7).
    endTzid: row.recurrence ? (row.end_tzid ?? null) : null,
  });
  const storedLength = Date.parse(stored.end) - Date.parse(stored.start);
  const savedLength = Date.parse(saved.end) - Date.parse(saved.start);
  return {
    anchorBefore: facts(stored),
    anchorAfter: facts(saved),
    appliedStart: answer.start,
    movedMinutes: answer.movedMinutes,
    newLengthMs: savedLength === storedLength ? null : savedLength,
  };
}

/**
 * The series as a zone answer leaves it (question 12 of stage 12): the
 * answer's start, the end keeping the length the series had, its rule and
 * exceptions, and the new zones of its start and its end (`zones`; one zone
 * on both edges where the answer moved the series as a whole). A
 * whole-series save measures the edit against this, not the stored series,
 * so the answer is not applied twice: a start the answer moved to the rule's
 * weekday is the start the edit begins from, and a date moved after the
 * answer counts on the new clock from there.
 */
export function zoneAppliedSeries<
  E extends {
    start: string;
    end: string;
    recurrence?: { rrule: string; exceptions: string[] } | null;
    tzid?: string | null;
    end_tzid?: string | null;
  },
>(series: E, answer: { start: string; rrule: string; exceptions: string[] }, zones: EventZones): E {
  const length = Date.parse(series.end) - Date.parse(series.start);
  const end = new Date(Date.parse(answer.start) + length).toISOString();
  const recurrence = { ...(series.recurrence ?? {}), rrule: answer.rrule, exceptions: answer.exceptions };
  return {
    ...series,
    start: answer.start,
    end,
    recurrence,
    tzid: zones.tzid,
    end_tzid: zones.end_tzid,
  };
}

/** The series a save of the whole series writes over, as the answers of
 *  the core leave it (question 12 of stage 12): their start, rule and
 *  exceptions, on the clock they were computed on, on both edges whatever
 *  the save writes (all-day switched on afterwards writes none). As loaded
 *  where no answer moved it onto another clock. Both editors read it for
 *  every save of the whole series, also one opened from an occurrence. */
export function seriesAsAnswered<
  E extends {
    start: string;
    end: string;
    recurrence?: { rrule: string; exceptions: string[] } | null;
    tzid?: string | null;
    end_tzid?: string | null;
  },
>(series: E, answer: ZoneAnswer | null, ruleClock: PickedZone | null): E {
  const rule = series.recurrence;
  if (ruleClock === null || !rule?.rrule) return series;
  return zoneAppliedSeries(
    series,
    answer ?? { start: series.start, rrule: rule.rrule, exceptions: rule.exceptions ?? [] },
    { tzid: ruleClock.tzid, end_tzid: ruleClock.tzid },
  );
}

/** The occurrence the fields are read against: where the last answer put
 *  it (`ZoneApplied.baselineStart`), as long as it was; the opened one
 *  where no answer moved it. */
export function occurrenceAsAnswered<E extends { start: string; end: string }>(
  occurrence: E,
  baseline: string | null,
): E {
  if (baseline === null) return occurrence;
  const moved = Date.parse(baseline) - Date.parse(occurrence.start);
  if (moved === 0 || Number.isNaN(moved)) return occurrence;
  return {
    ...occurrence,
    start: baseline,
    end: new Date(Date.parse(occurrence.end) + moved).toISOString(),
  };
}

