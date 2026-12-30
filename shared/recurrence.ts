import { coreRule } from './core';
import type { GivenSeries } from './generated/GivenSeries';
import { seriesClockZone } from './seriesClock';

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
 */
export function answerTargetId<E extends RecurringEventLike>(
  event: E,
  scope: 'series' | 'occurrence' | 'this_and_future' | null | undefined,
): string | null {
  if (scope === 'this_and_future') return null;
  const slot = occurrenceIsoOf(event);
  if (scope === 'series' || slot == null) return seriesIdOf(event);
  return overrideIdFor(seriesIdOf(event), slot);
}

/**
 * What the user has before them when they answer a meeting, as the host compares it with
 * what stands there by now: the occurrence that was opened, by the id of its slot and at
 * the time it was shown at, or the event itself.
 */
export function seenToAnswer<E extends RecurringEventLike>(event: E): E {
  const slot = occurrenceIsoOf(event);
  return slot == null ? event : { ...event, id: overrideIdFor(seriesIdOf(event), slot) };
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

/** When the occurrence of `series` starts that the instant `slot` names, in ms;
 *  `null` where the series does not take place there. */
function occurrenceNamed(series: GivenSeries, slot: number): number | null {
  const at = coreRule('occurrence_named', series, localTimeZone(), new Date(slot).toISOString());
  return at === null ? null : new Date(at).getTime();
}
