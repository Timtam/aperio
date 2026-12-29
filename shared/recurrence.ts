import { coreRule } from './core';
import type { GivenClock } from './generated/GivenClock';
import type { GivenRow } from './generated/GivenRow';
import type { GivenSeries } from './generated/GivenSeries';
import {
  expansionClock,
  seriesClockZone,
  type ClockChangeAnswer,
  type SeriesClockChange,
} from './seriesClock';
import { seriesEnd, untilThrough, type SeriesEnd } from './wallClock';
import type { FieldClock } from './clockFields';

// The rows of the core's expander (`cal_core::expansion`), and what the forms
// ask about a series. Generic over a minimal `RecurringEventLike`: any event
// with id/start/end and the `{rrule, exceptions}` recurrence shape works.

/** The minimal event shape the expander needs. Both the desktop and mobile
 *  `CalendarEvent` satisfy it. */
export interface RecurringEventLike {
  id: string;
  /** The name it had until its provider gave it one (`shared/ownNames.ts`). */
  was?: string | null;
  /** RFC-3339 (UTC) start/end of the master event. */
  start: string;
  end: string;
  /** An all-day event: its start is LOCAL MIDNIGHT of its day, and its series
   *  repeats on the device's calendar days rather than on UTC (decision 48a).
   *  Absent reads as a timed event, which is what a source without the field
   *  can only be. */
  all_day?: boolean;
  /** Cancelled/tombstone flag. A cancelled RECURRENCE-ID override (its id carries
   *  `::rid::`) is a pure deletion marker — `expandAll` uses it to suppress the
   *  master's occurrence and then drops it, so a deleted occurrence vanishes. */
  cancelled?: boolean;
  recurrence: {
    rrule: string;
    exceptions: string[];
  } | null;
  /** The zone of the event's start (DESIGN-event-time-zone.md, T1); for a
   *  series, the IANA zone it repeats on (e.g. `America/New_York`). A zone →
   *  expand in it so occurrences keep their local wall-clock across DST;
   *  absent/null, a UTC name, or a name tzdata does not know → expand in UTC
   *  (see `seriesClock.ts`). */
  tzid?: string | null;
  /** The zone of the event's end (T1), as stored; the expansion never reads
   *  it, a split hands it on to the series it writes. */
  end_tzid?: string | null;
}

/** What the series helpers read of an event: whether it repeats, and the zone
 *  of its start. */
interface ZonedSeriesLike {
  all_day?: boolean;
  recurrence?: unknown;
  tzid?: string | null;
}

/**
 * The zone a series repeats on: the event's zone where it repeats, none for
 * an event that does not. The core's `Event::series_zone`
 * (DESIGN-event-time-zone.md, T1).
 */
export function seriesZoneOf(event: { recurrence?: unknown; tzid?: string | null }): string | null {
  return event.recurrence ? (event.tzid ?? null) : null;
}

/** An expanded per-occurrence copy of `E`: same fields, but `start`/`end`
 *  shifted to the occurrence, a unique `id`, and the master id kept as
 *  `series_id` so the edit/delete layer can find the underlying row. */
export type ExpandedOccurrence<E extends RecurringEventLike> = E & {
  series_id: string;
  occurrence_start: string;
};

/** What a series repeats by. */
type SeriesFacts = {
  start: string;
  all_day?: boolean;
  recurrence: { rrule: string; exceptions?: string[] };
  tzid?: string | null;
};

/** Whether `event` repeats by a rule. */
function repeats<E extends RecurringEventLike>(event: E): event is E & SeriesFacts {
  return !!event.recurrence?.rrule;
}

/** A series as the core reads it. */
function given(series: SeriesFacts): GivenSeries {
  return {
    start: series.start,
    rrule: series.recurrence.rrule,
    exceptions: series.recurrence.exceptions ?? [],
    all_day: series.all_day === true,
    tzid: series.tzid ?? null,
  };
}

/** A row as the core reads it. */
export function givenRow(event: RecurringEventLike): GivenRow {
  return {
    id: event.id,
    start: event.start,
    end: event.end,
    cancelled: event.cancelled === true,
    series: repeats(event) ? given(event) : null,
  };
}

/** The clock a series repeats on, as the core reads it. */
export function givenClock(tzid: string | null | undefined, allDay: boolean): GivenClock {
  return { all_day: allDay, tzid: tzid ?? null, device: localTimeZone() };
}

/** An instant of the core as the frontends write it. */
export function instant(at: string): string {
  return new Date(at).toISOString();
}

/** The row of the occurrence of `series` at `start`, named after both. A series that
 *  got its provider's name lately still says the one it had (`was`), and so does the
 *  occurrence: a view knows its row again. */
export function occurrenceRow<E extends RecurringEventLike>(
  series: E,
  start: Date,
  end: Date,
): ExpandedOccurrence<E> {
  const slot = start.toISOString();
  return {
    ...series,
    id: `${series.id}@${slot}`,
    ...(series.was != null && { was: `${series.was}@${slot}` }),
    series_id: series.id,
    occurrence_start: slot,
    start: slot,
    end: end.toISOString(),
  };
}

/**
 * The `nth` occurrence (counted from 1) of a series' rule, as an instant;
 * `null` when it has fewer, or the rule cannot be read.
 */
export function nthOccurrence(series: SeriesFacts, nth: number): string | null {
  const at = coreRule('nth_occurrence', given(series), localTimeZone(), nth);
  return at === null ? null : new Date(at).toISOString();
}

/**
 * The instant that names the occurrence at `slot` in a series written anew: a
 * series of days is written by its dates, so the instant another writer stored
 * for a day (midnight UTC, the local midnight of a zone nearby, decision 95)
 * becomes this device's midnight of the day it names. A timed series' slot
 * stays the instant it is.
 */
export function slotWrittenAnew(series: ZonedSeriesLike, slot: number): number {
  return series.all_day === true ? dayNamedBy(slot) : slot;
}

/** The device's midnight of the day an all-day instant names, which may be
 *  spelled by another zone's. */
export function dayNamedBy(instant: number): number {
  // Midnight again from half a day on: the instant lies within that of its day.
  const day = new Date(instant + 12 * 60 * 60 * 1000);
  day.setHours(0, 0, 0, 0);
  return day.getTime();
}

// `Intl.DateTimeFormat` construction is comparatively costly; memoise one
// formatter per zone. Constructing it throws `RangeError` for a zone Intl can't
// resolve, which is how `usableZone` detects one.
const zoneFormatters = new Map<string, Intl.DateTimeFormat>();
function zoneFormatter(tzid: string): Intl.DateTimeFormat {
  let f = zoneFormatters.get(tzid);
  if (!f) {
    f = new Intl.DateTimeFormat('en-US', {
      timeZone: tzid,
      hourCycle: 'h23',
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
    zoneFormatters.set(tzid, f);
  }
  return f;
}

/**
 * Offset in ms such that `wall-clock = instant + offset` for `tzid` at `instant`
 * (e.g. −4h for America/New_York in summer). Computed via `Intl` with an
 * explicit `timeZone`, so it never depends on the process's own zone.
 */
function zoneOffsetMs(instant: Date, tzid: string): number {
  const parts = zoneFormatter(tzid).formatToParts(instant);
  const get = (type: string): number =>
    Number(parts.find((p) => p.type === type)?.value);
  const asIfUtc = Date.UTC(
    get('year'),
    get('month') - 1,
    get('day'),
    get('hour') % 24, // some engines report midnight as 24 under h23
    get('minute'),
    get('second'),
  );
  return asIfUtc - instant.getTime();
}

/** What the core needs to read a series' end: its start, whether it is
 *  all-day, and the zone name it stores. */
export interface SeriesEndFacts {
  start: string;
  allDay: boolean;
  tzid: string | null;
}

/** The facts a stored series' end is read on. */
export function endFacts(series: { start: string } & ZonedSeriesLike): SeriesEndFacts {
  return {
    start: series.start,
    allDay: series.all_day === true,
    tzid: seriesZoneOf(series),
  };
}

/**
 * The core's reading of a series' end, asked once per series and clock: the
 * views expand every series on screen on every render, and the answer only
 * changes with the rule, the start, the zone or the device's zone. Kept small,
 * since an edited rule asks with every keystroke.
 */
const endReadings = new Map<string, SeriesEnd | null>();
function readEnd(rruleBody: string, facts: SeriesEndFacts, deviceZone: string | null): SeriesEnd | null {
  const key = JSON.stringify([rruleBody, facts.start, facts.allDay, facts.tzid, deviceZone]);
  const known = endReadings.get(key);
  if (known !== undefined) return known;
  const answer = seriesEnd(rruleBody, facts.start, facts.allDay, facts.tzid, deviceZone);
  const reading = answer?.end ?? null;
  if (endReadings.size >= 2000) endReadings.clear();
  endReadings.set(key, reading);
  return reading;
}

/** `YYYY-MM-DDTHH:MM:SS`, with or without `Z`, as an RRULE's UTC date-time. */
function ruleDateTime(text: string): string {
  return `${text.replace(/[-:]/g, '').slice(0, 15)}Z`;
}

/**
 * How a series' end reads on the clock it repeats on: the core's answer
 * (`cal_core::read_series_end`), asked once per rule and facts. `deviceZone`
 * is read only for a series of days. `null` where the rule has no `UNTIL` or
 * cannot be read.
 */
export function seriesEndOf(
  rrule: string,
  facts: SeriesEndFacts,
  deviceZone: string | null,
): SeriesEnd | null {
  return readEnd(rrule.trim().replace(/^RRULE:/i, ''), facts, deviceZone);
}

/** The calendar a series is stored in, as far as how it stores an end goes. */
export interface EndsByDateCalendar {
  recurrence_capabilities?: { ends_by_date?: boolean } | null;
}

/**
 * Whether `calendar` stores a series' end as a date, counted whole on the
 * series' clock (manifest `recurrence.ends_by_date`; DESIGN-series-time-zone.md,
 * 140a). Shared code reads the capability only through this, never by the
 * adapter's name. A calendar not known reads `false`: the 105a reading.
 */
export function endsByDateOf(calendar: EndsByDateCalendar | null | undefined): boolean {
  return calendar?.recurrence_capabilities?.ends_by_date === true;
}

/**
 * Whether `calendar` takes no series at all: its adapter names no frequency it
 * can store, as the phone's own calendars do (decision 138). A calendar not
 * known reads `false`: the adapter then refuses the rule itself
 * (`series-not-storable`), which it does in any case.
 */
export function takesNoSeries(
  calendar:
    | { recurrence_capabilities?: { frequencies?: readonly unknown[] } | null }
    | null
    | undefined,
): boolean {
  return calendar?.recurrence_capabilities?.frequencies?.length === 0;
}

/** A rule's UNTIL as written, or `null`. */
export function untilTextOf(rrule: string): string | null {
  return /(?:^|[;:])\s*UNTIL=([^;]*)/i.exec(rrule)?.[1]?.trim() ?? null;
}

/** The rule with its UNTIL written as `value`; a leading `RRULE:` stays. */
function replacedUntil(rrule: string, value: string): string {
  return rrule.replace(/((?:^|[;:])\s*UNTIL=)[^;]*/i, `$1${value}`);
}

/** The rule without its UNTIL: it repeats on for as long as it is read. A
 *  leading `RRULE:` stays. */
export function ruleWithoutUntil(rrule: string): string {
  const [, prefix = '', body = ''] = /^(RRULE:)?(.*)$/is.exec(rrule.trim()) ?? [];
  return (
    prefix +
    body
      .split(';')
      .filter((part) => part.trim() !== '' && !/^\s*UNTIL=/i.test(part))
      .join(';')
  );
}

/** The rule ending by the UNTIL `value`: its own replaced, or added last
 *  where it names none. A leading `RRULE:` stays. */
export function ruleWithUntil(rrule: string, value: string): string {
  return untilTextOf(rrule) === null ? `${rrule};UNTIL=${value}` : replacedUntil(rrule, value);
}

/** `YYYY-MM-DD` from the first eight digits of an UNTIL, or `null`. */
function untilDigitsDay(until: string): string | null {
  const m = /^(\d{4})(\d{2})(\d{2})/.exec(until);
  return m ? `${m[1]}-${m[2]}-${m[3]}` : null;
}

/** The core's answers about a zone change with a typed end (141a), `until`
 *  as it stood, written back into each rule it wrote: the core was asked
 *  about the rule without it. */
export function withTypedEnd(change: SeriesClockChange, until: string): SeriesClockChange {
  const typed = (answer: ClockChangeAnswer): ClockChangeAnswer =>
    answer.outcome === 'changed' ? { ...answer, rrule: ruleWithUntil(answer.rrule, until) } : answer;
  return { ...change, asNow: typed(change.asNow), asRule: typed(change.asRule) };
}

/**
 * The UNTIL, as the rule stores it, that ends a series through `day`
 * (`YYYY-MM-DD`) on its clock (`cal_core::until_through`): `DT235959Z` where
 * that reads through the day on these facts, else the day's last instant on
 * the series' clock. `null` where the core gives no answer: facts that name
 * no instant, or a call that fails (a library older than the op).
 */
export function untilThroughText(day: string, rrule: string, facts: SeriesEndFacts): string | null {
  let at: string | undefined;
  try {
    at = untilThrough(day, rrule, facts.start, facts.allDay, facts.tzid)?.at;
  } catch {
    return null;
  }
  return at === undefined ? null : ruleDateTime(at);
}

/**
 * A stored rule ready to be counted, moved or carried to another calendar, its end settled
 * on the facts of the calendar it is read from (`cal_core::series_times::carried_end`; D1,
 * D4). `endsByDate` is whether that one stores an end as a date.
 */
export function carriedEnd(rrule: string, facts: SeriesEndFacts, endsByDate: boolean): string {
  const clock = givenClock(facts.tzid, facts.allDay);
  return coreRule('carried_end', rrule, facts.start, clock, endsByDate);
}

/**
 * Whether `rrule` repeats at most once a day, the only rules whose end is a
 * day (DESIGN-series-time-zone.md, part 3 of stage 12): not hourly or faster,
 * and at most one value in each of BYHOUR, BYMINUTE and BYSECOND. The end of
 * any other rule is a moment, and the day state (`{D}T235959Z`) would stretch
 * it to the whole day: such a rule keeps its end as written.
 */
export function endIsADay(rrule: string): boolean {
  const freq = /(?:^|[;:])\s*FREQ=([A-Z]+)/i.exec(rrule)?.[1]?.toUpperCase();
  if (freq === 'HOURLY' || freq === 'MINUTELY' || freq === 'SECONDLY') return false;
  return ['BYHOUR', 'BYMINUTE', 'BYSECOND'].every((part) => {
    const value = new RegExp(`(?:^|[;:])\\s*${part}=([^;]*)`, 'i').exec(rrule)?.[1];
    return value === undefined || !value.includes(',');
  });
}

/**
 * The rule a new series is saved with (DESIGN-series-time-zone.md, 141a, D3).
 * A rule that is not a stored series' own keeps its end as the day the user
 * typed, `{D}T235959Z`, while the form is open; on save it is spelled through
 * that day on the facts being saved (`untilThroughText`). For rules in that
 * day state only: a stored series' end is read and written on its own facts
 * (`parseRRule`, `buildRRule`). All-day facts, no such end, or no answer from
 * the core leave the rule as it is.
 */
export function settledEnd(rrule: string | null, facts: SeriesEndFacts): string | null {
  if (rrule === null || facts.allDay || !endIsADay(rrule)) return rrule;
  const until = untilTextOf(rrule);
  if (until === null || !/^\d{8}T235959Z$/i.test(until)) return rrule;
  const day = untilDigitsDay(until);
  if (day === null) return rrule;
  const text = untilThroughText(day, rrule, facts);
  return text === null ? rrule : replacedUntil(rrule, text);
}

/**
 * A stored rule as a new form holds it (a prefill from another event): its
 * end settled on its source (`carriedEnd`), then turned into the day it
 * reaches on the source's clock, in day state, `{D}T235959Z`, which the save
 * spells on the new event's facts (`settledEnd`). All-day rules, rules
 * without an UNTIL, rules with a COUNT and rules whose end is a moment, not a
 * day (`endIsADay`), stay as they are; an end the core gives no day for stays
 * as carried.
 */
export function asTypedEnd(
  rrule: string | null,
  facts: SeriesEndFacts,
  endsByDate: boolean,
): string | null {
  if (rrule === null || facts.allDay) return rrule;
  // A rule that repeats more than once a day keeps a moment as its end; one
  // the 105a guard alone reads as a cut is settled on its source first, so
  // the text keeps its meaning when the start or the zone changes later.
  if (!endIsADay(rrule)) return carriedEnd(rrule, facts, endsByDate);
  if (untilTextOf(rrule) === null || /(?:^|[;:])\s*COUNT=/i.test(rrule)) return rrule;
  const carried = carriedEnd(rrule, facts, endsByDate);
  const day = seriesEndOf(carried, facts, null)?.endDay;
  return day ? replacedUntil(carried, `${day.replace(/-/g, '')}T235959Z`) : carried;
}

/**
 * The rule an editor holds for a series read from a file (136a; DESIGN-
 * series-time-zone.md, stage 12, part 3): its end read ONCE as a day on the
 * file's own facts — its start, its kind and its zone — when the editor is
 * filled (`asTypedEnd`). A file stores no end as a date, so an end the 105a
 * guard alone reads as a cut counts as the day before it. From then on the end
 * is the typed day, `{D}T235959Z`, as a new series' (141a, D3), and the save
 * spells it on the facts it saves (`settledEnd`): a time or zone changed in
 * the editor keeps the last day.
 */
export function importedRule(file: {
  start: string;
  all_day?: boolean;
  recurrence?: { rrule?: string | null } | null;
  tzid?: string | null;
}): string | null {
  return asTypedEnd(file.recurrence?.rrule ?? null, endFacts(file), false);
}

/** A zone the core accepted, if THIS device's `Intl` can also use it; `null`
 *  otherwise, which expands in UTC rather than dropping the series. The
 *  formatter it probes with is the memoised one every occurrence then uses. */
function usableZone(zone: string | null): string | null {
  if (!zone) return null;
  try {
    zoneFormatter(zone);
    return zone;
  } catch {
    return null;
  }
}

/** Whether this device's `Intl` can use `zone`. A form shows the fields of a
 *  series on a zone that fails it on UTC: the editors tell the core
 *  which zones fail it (`deviceZoneFacts`), and its view names the series'
 *  (`EdgeView.unusable`). */
export function zoneUsableHere(zone: string): boolean {
  return usableZone(zone) !== null;
}

/**
 * The `YYYY-MM-DD` day `iso` falls on in the clock a series recurs in: its zone, the
 * DEVICE's days for an all-day series (48a), or UTC. For a zoned series it can differ from
 * the day the device shows.
 *
 * `allDay` is the series' own flag, and it decides: an all-day series carries no zone.
 */
export function seriesDayKey(
  iso: string,
  tzid: string | null | undefined,
  allDay: boolean,
): string {
  return coreRule('series_day', iso, givenClock(tzid, allDay));
}

/** `iso` moved by `days` whole days on the clock a series recurs in, and placed at
 *  `timeOf`'s time of day on that clock when given. */
export function moveSeriesInstant(
  iso: string,
  tzid: string | null | undefined,
  allDay: boolean,
  days: number,
  timeOf?: string,
): string {
  const clock = givenClock(tzid, allDay);
  return instant(coreRule('moved_instant', iso, clock, days, timeOf ?? null));
}

/** A rule's UTC `UNTIL`, moved on the series' clock the way its start moved from `from` to
 *  `to`; `undefined` when the rule has none, or moving it by days gives the same. */
export function movedSeriesUntil(
  rrule: string,
  tzid: string | null | undefined,
  allDay: boolean,
  from: string,
  to: string,
): string | undefined {
  return coreRule('moved_until', rrule, givenClock(tzid, allDay), from, to) ?? undefined;
}

/**
 * The host's current IANA time zone as the runtime spells it (e.g.
 * `America/New_York`, or `Asia/Calcutta` from V8), or `null` when it reports
 * none, a UTC name, or a name tzdata does not know (`+00:00`, `Etc/Unknown`):
 * the same rule a stored zone is read by. The expansion reads a series of
 * days on it (48a); a new event's zone is the core's (`newEventZones`, E1).
 */
export function localTimeZone(): string | null {
  let tz: string | undefined;
  // Only the runtime's read is guarded. The rule below throws when the core is
  // not installed, and swallowing that would quietly read every series of
  // days on UTC.
  try {
    // The formatter is memoised: building one costs real time and every
    // all-day series on screen asks (48a). It fixes its zone when it is
    // built, so it is built again when the device may have changed zone:
    // at once where the clock `Date` reads days on changed (the views place
    // every day by that clock, and a series of days read on another would
    // slip a day beside them), and at the latest a second after the last
    // build, for two zones the key cannot tell apart (R2). That recheck
    // takes the fresh zone only where it reads the clock `Date` reads: on a
    // runtime whose `Date` still holds the old zone, the series stays with
    // the days the views place.
    const now = new Date();
    const clock = dateClockKey(now);
    const builtAgo = Math.abs(now.getTime() - deviceFormatterBuilt);
    let formatter = deviceFormatter;
    const clockMoved = clock !== deviceFormatterClock;
    if (formatter === null || clockMoved || builtAgo >= DEVICE_ZONE_RECHECK_MS) {
      const fresh = new Intl.DateTimeFormat();
      if (formatter === null || clockMoved || zoneReadsClock(fresh.resolvedOptions().timeZone, now, clock)) {
        formatter = fresh;
      }
      deviceFormatter = formatter;
      deviceFormatterClock = clock;
      deviceFormatterBuilt = now.getTime();
    }
    tz = formatter.resolvedOptions().timeZone;
  } catch {
    return null;
  }
  return seriesClockZone(tz);
}

/** The formatter {@link localTimeZone} reads the device's zone from. */
let deviceFormatter: Intl.DateTimeFormat | null = null;

/** The {@link dateClockKey} the formatter was built under. */
let deviceFormatterClock = '';

/** When the formatter was built, in ms since the epoch. */
let deviceFormatterBuilt = 0;

/** How long a formatter stands without a change of the key: a render of
 *  every series on screen shares one, and a zone change the key misses is
 *  seen a second later, where `Date` reads it too. */
const DEVICE_ZONE_RECHECK_MS = 1000;

/**
 * The offsets `Date` reads now and on this year's first of January and of
 * July: cheap beside a formatter, and different for most pairs of clocks
 * that set days apart this year, also two that agree in winter or in summer
 * alone (Berlin and Lagos, or Berlin and Johannesburg). Two zones that
 * change on other days of the same months share it most of the year and
 * set days apart for weeks (Athens and Cairo, in spring and in autumn); the
 * recheck finds those.
 */
function dateClockKey(now: Date): string {
  return clockProbes(now)
    .map((at) => at.getTimezoneOffset())
    .join(',');
}

/** The instants {@link dateClockKey} reads: now, and this year's first of
 *  January and of July on the clock `Date` reads. */
function clockProbes(now: Date): Date[] {
  const year = now.getFullYear();
  return [now, new Date(year, 0, 1), new Date(year, 6, 1)];
}

/** Whether `zone` reads at {@link clockProbes} the offsets `Date` gave as
 *  `clock`. A zone `Intl` cannot read never does. */
function zoneReadsClock(zone: string, now: Date, clock: string): boolean {
  try {
    return (
      clockProbes(now)
        .map((at) => Math.round(-zoneOffsetMs(at, zone) / 60_000))
        .join(',') === clock
    );
  } catch {
    return false;
  }
}

/**
 * The device's zone name exactly as the runtime reports it (`Asia/Calcutta`,
 * `Europe/Kiev`, `UTC`, `+00:00`), or `null` when it reports none. The zone
 * list reads it so (decision 118a): the core resolves the name itself, and
 * a pick of the device's own zone is written in this spelling where the
 * device cannot use tzdata's (117a). {@link localTimeZone} reads it as a
 * series clock, from a formatter it keeps until `Date`'s clock changes, a
 * second at most.
 *
 * Read afresh on every call, not from {@link localTimeZone}'s memoised
 * formatter: a formatter fixes its zone when it is built, and a new event
 * gets the zone the device is in NOW (E1). Only forms and creates ask, so the
 * cost does not add up.
 */
export function deviceZoneName(): string | null {
  try {
    return new Intl.DateTimeFormat().resolvedOptions().timeZone || null;
  } catch {
    return null;
  }
}

/** The listed zones this device's clock library refuses, read once. */
let refusedListed: readonly string[] | null = null;

/**
 * The names this device's clock library refuses, for the zone list's groups
 * (`unusable`, 127a): every listed zone it refuses, read once per session,
 * and the series' stored name in its own spelling when it refuses that (a
 * group keeps the stored zone as it is spelled, 120a). `listed` is the zone
 * list's names by position.
 */
export function unusableZones(listed: readonly string[], stored: string | null): string[] {
  refusedListed ??= Object.freeze(listed.filter((zone) => !zoneUsableHere(zone)));
  const refused = [...refusedListed];
  if (stored !== null && stored !== '' && !zoneUsableHere(stored) && !refused.includes(stored)) {
    refused.push(stored);
  }
  return refused;
}

/**
 * The start and end a whole series gets from an edit made on the fields of one of its
 * occurrences (`cal_core::series_times::times_from_occurrence`). `fieldClock` is the clock
 * the form's start fields stand on.
 */
export function seriesTimesFromOccurrenceEdit(
  series: { start: string; end: string },
  tzid: string | null | undefined,
  occurrence: { start: string; end: string },
  edited: { start: string; end: string },
  allDay: boolean,
  fieldClock: FieldClock = { kind: 'device' },
): { start: string; end: string } {
  const times = ({ start, end }: { start: string; end: string }) => ({ start, end });
  const moved = coreRule(
    'times_from_occurrence',
    times(series),
    times(occurrence),
    times(edited),
    givenClock(tzid, allDay),
    fieldClock.kind === 'device' ? null : fieldClock.tzid,
  );
  return { start: instant(moved.start), end: instant(moved.end) };
}

/**
 * The recurrence of a series with its exceptions at its new time of day, when an edit of
 * the whole series changed that (`cal_core::series_times::exceptions_at_new_time`). `tzid`
 * is the zone the series repeats on (`seriesZoneOf`).
 */
export function exceptionsAtSeriesTime<R extends { rrule: string; exceptions: string[] }>(
  recurrence: R | null,
  tzid: string | null | undefined,
  previousStart: string,
  start: string,
  allDay: boolean,
): R | null {
  if (!recurrence || recurrence.exceptions.length === 0) return recurrence;
  const { rrule, exceptions } = recurrence;
  const moved = coreRule(
    'exceptions_at_new_time',
    { rrule, exceptions },
    previousStart,
    start,
    givenClock(tzid, allDay),
  );
  const isMoved = moved.some((at, i) => Date.parse(at) !== Date.parse(exceptions[i]));
  return isMoved ? { ...recurrence, exceptions: moved.map(instant) } : recurrence;
}

/**
 * Marker in an override instance's id, separating the recurring series'
 * `{href}|{uid}` from the RECURRENCE-ID instant it replaces (e.g.
 * `…|uid::rid::2026-06-14T13:00:00Z`). Mirrors `RECURRENCE_ID_MARKER` in the
 * CalDAV adapter's iCalendar mapping (`crates/ical-mapping/src/mapping.rs`),
 * which mints these ids — keep the two in sync.
 */
export const RECURRENCE_ID_MARKER = '::rid::';

/**
 * The original occurrence instant (ISO) a RECURRENCE-ID override replaces, or
 * `null` for a master / plain event. Read off the id the CalDAV adapter minted.
 */
export function overrideRecurrenceIso<E extends RecurringEventLike>(
  event: E,
): string | null {
  const i = event.id.indexOf(RECURRENCE_ID_MARKER);
  return i < 0 ? null : event.id.slice(i + RECURRENCE_ID_MARKER.length);
}

/**
 * The id that ADDRESSES one occurrence of `seriesId` as an exception — the
 * `{series}::rid::{slot}` shape every adapter that can hold one understands
 * (`cal_core::split_override_id`, decision 79b).
 *
 * This is a REQUEST: the surfaces mint it to say which occurrence they mean,
 * and the adapter answers with the id of its own making, in its own spelling.
 * The slot is written to the second, as the adapters write it, because an id
 * is read by people too — the instant itself is what is compared, never the
 * text.
 */
export function overrideIdFor(seriesId: string, occurrenceIso: string): string {
  const at = new Date(occurrenceIso);
  const slot = Number.isNaN(at.getTime())
    ? occurrenceIso
    : at.toISOString().replace(/\.\d{3}Z$/, 'Z');
  return `${seriesId}${RECURRENCE_ID_MARKER}${slot}`;
}

/**
 * The id an answer to a meeting (accept, tentative, decline) addresses, by the
 * scope the editor was opened on. One occurrence of a series — opened as
 * "only this occurrence", or a row that is one occurrence and was opened
 * without a scope — is `{series}::rid::{slot}` ({@link overrideIdFor}): the
 * host answers that occurrence alone, or refuses, and never the series (Toni,
 * 2026-11-30: one occurrence declined from Aperio declined the whole series).
 * The series is answered by its own id. "This and all following" is `null`:
 * no provider answers a run of occurrences.
 *
 * `slot` is the occurrence's slot where the row does not name it itself (the
 * phone's editor holds the series and the slot apart).
 */
export function answerTargetId<E extends RecurringEventLike>(
  event: E,
  scope: 'series' | 'occurrence' | 'this_and_future' | null | undefined,
  slot: string | null = occurrenceIsoOf(event),
): string | null {
  if (scope === 'this_and_future') return null;
  if (scope === 'series' || slot == null) return seriesIdOf(event);
  return overrideIdFor(seriesIdOf(event), slot);
}

/**
 * What the user has before them when they answer a meeting, as the host compares it with
 * what stands there by now: the occurrence that was opened, by the id of its slot and at
 * the time it was shown at, or the event itself. `scope` and `slot` as for
 * {@link answerTargetId}.
 */
export function seenToAnswer<E extends RecurringEventLike>(
  event: E,
  scope: 'series' | 'occurrence' | 'this_and_future' | null | undefined,
  slot: string | null = occurrenceIsoOf(event),
): E {
  const own = occurrenceIsoOf(event);
  const at = scope === 'series' ? own : slot;
  if (at == null) return event;
  const seen: E = own == null ? occurrenceOfSeries(event, at) : event;
  return { ...seen, id: overrideIdFor(seriesIdOf(event), at) };
}

/**
 * The series (master) id a RECURRENCE-ID override belongs to, or `null` for a
 * master / plain event.
 */
export function overrideSeriesId<E extends RecurringEventLike>(
  event: E,
): string | null {
  const i = event.id.indexOf(RECURRENCE_ID_MARKER);
  return i < 0 ? null : event.id.slice(0, i);
}

/**
 * What `events` show inside `range`, both ends included, in the order it starts:
 * the core's answer (`cal_core::expand`), as rows.
 *
 * The result is `E[]` (occurrences are assignment-compatible with `E`); callers
 * that need the underlying series read `series_id` via {@link seriesIdOf}. A row
 * that does not repeat, or whose rule cannot be read, comes back as it is. A
 * changed occurrence arrives as a row of its own whose id names the series and
 * the slot it stands in for (`::rid::`); the series leaves that slot out, and a
 * cancelled one leaves it empty.
 */
export function expandAll<E extends RecurringEventLike>(
  events: E[],
  range: { start: Date; end: Date },
): E[] {
  const [from, to] = [range.start.toISOString(), range.end.toISOString()];
  return coreRule('expand', events.map(givenRow), localTimeZone(), from, to).map(({ row, occurrence }) =>
    occurrence === null
      ? events[row]
      : occurrenceRow(events[row], new Date(occurrence.start), new Date(occurrence.end)),
  );
}

/** Type guard: a synthetic occurrence vs a regular/master event. */
export function isExpandedOccurrence<E extends RecurringEventLike>(
  event: E,
): event is ExpandedOccurrence<E> {
  return (
    'series_id' in event &&
    typeof (event as ExpandedOccurrence<E>).series_id === 'string'
  );
}

/**
 * Underlying series id for an event row: the master's `series_id` for an
 * expanded occurrence, else `event.id`. Keying off `series_id` (not
 * `id.split('@')[0]`) is the canonical fix — Aperio CalDAV UIDs themselves
 * contain `@aperio`, so the split shortcut dropped half the master UID.
 */
export function seriesIdOf<E extends RecurringEventLike>(event: E): string {
  if (isExpandedOccurrence(event)) return event.series_id;
  // An OVERRIDE — a real row the provider sent for one modified occurrence —
  // is just as much part of a series, and its id carries the master's in front
  // of the marker. This used to return the override's own id, so "the whole
  // series" acted on the single row the user had opened and left the series
  // untouched.
  return overrideSeriesId(event) ?? event.id;
}

/**
 * Whether a row is ONE occurrence of a recurring series — expanded by us from
 * a master, or sent by the provider as a modified occurrence.
 *
 * The distinction that matters to a user is "does acting on this need to ask
 * about scope", and both shapes answer yes. Only one of them satisfies
 * {@link isExpandedOccurrence}, which is a type guard for the synthetic shape
 * and stays narrow: an override has no `occurrence_start` field, so widening
 * the guard would let code read one that is not there.
 *
 * Every surface that opens a scope prompt, or that must not silently act on a
 * whole series, asks THIS.
 */
export function isSeriesOccurrence<E extends RecurringEventLike>(
  event: E,
): boolean {
  return isExpandedOccurrence(event) || overrideRecurrenceIso(event) != null;
}

/**
 * Whether a row is a provider override: a real row the provider sent for one
 * modified occurrence (its id names the series and the slot it replaces), not
 * an occurrence we expanded from a master.
 *
 * Editing "just this one" on such a row updates the row itself, by its own id.
 * There is nothing to carve out of the series — it already skips that slot —
 * and carving would delete the provider's exception and leave a detached copy.
 * Desktop and phone both ask this, so the two editors decide the same way.
 */
export function isProviderOverride<E extends RecurringEventLike>(
  event: E,
): boolean {
  return !isExpandedOccurrence(event) && overrideRecurrenceIso(event) != null;
}

/**
 * Occurrence-start ISO for an expanded occurrence, else `null` for a master.
 * Drives "delete only this occurrence" (append onto the master's EXDATE).
 */
export function occurrenceIsoOf<E extends RecurringEventLike>(
  event: E,
): string | null {
  if (isExpandedOccurrence(event)) return event.occurrence_start;
  // An override's instant is the RRULE slot it REPLACES, which is what an
  // EXDATE has to name — not where the user moved it to. Returning `null` here
  // is what made "delete just this one" bail out silently on an edited
  // occurrence: the caller reads the instant first and returns when it is
  // absent.
  return overrideRecurrenceIso(event);
}

/** A rule read from a cut on, without a prefix: its COUNT, which counts from the series'
 *  first occurrence, less the occurrences before the cut (decision 121). */
export function ruleFromCut(rrule: string, occurrencesBeforeCutoff: number): string {
  return coreRule('rule_from_cut', rrule, occurrencesBeforeCutoff);
}

/**
 * The occurrence of `master` at `slotIso`, shaped as the views expand it.
 *
 * For a slot the master's own expansion does not produce — one the provider
 * keeps as a row of its own, which the master skips — so an editor can open
 * "this and all following" on the series at that point, with the series'
 * fields, as it does for any other occurrence (decision 126).
 */
export function occurrenceOfSeries<E extends RecurringEventLike>(
  master: E,
  slotIso: string,
): ExpandedOccurrence<E> {
  // A series of days names its slot as a DAY, and another writer may have
  // spelled that day hours off this device's local midnight (decision 95): it
  // opens on the series' own occurrence that day names, as the views show it.
  // With none that close, the slot stays as written — nothing is guessed.
  let at = new Date(slotIso).getTime();
  if (master.all_day === true && repeats(master) && Number.isFinite(at)) {
    const named = occurrenceNamed({ ...given(master), exceptions: [] }, at);
    if (named !== null) at = named;
  }
  const slot = new Date(at);
  // A length that cannot be read is none: the occurrence still opens, where
  // an invalid instant would throw inside the load that opens it.
  const length = new Date(master.end).getTime() - new Date(master.start).getTime();
  const duration = Number.isFinite(length) ? Math.max(0, length) : 0;
  return occurrenceRow(master, slot, new Date(slot.getTime() + duration));
}

/**
 * The day the last occurrence of a bounded series falls on, `YYYY-MM-DD` on the
 * series' own clock, or `null` (`cal_core::last_occurrence_day`).
 *
 * `UNTIL` is a BOUND, not an occurrence, and three providers write it three
 * ways: Aperio and Exchange as the end of the day in UTC, Apple as the local
 * end of day expressed in UTC, and a truncation as one second before the cut.
 * Reading the digits would name a day the series does not meet, so the repeat
 * sentence asks what the calendar asks (decision 85a).
 */
export function lastOccurrenceDayKey(event: RecurringEventLike): string | null {
  return repeats(event) ? coreRule('last_occurrence_day', given(event), localTimeZone()) : null;
}

/** When the occurrence of `series` starts that the instant `slot` names, in ms;
 *  `null` where the series does not take place there. */
function occurrenceNamed(series: GivenSeries, slot: number): number | null {
  const at = coreRule('occurrence_named', series, localTimeZone(), new Date(slot).toISOString());
  return at === null ? null : new Date(at).getTime();
}
