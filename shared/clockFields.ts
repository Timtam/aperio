// Date and time fields on a clock — the form's half of stage 8 of
// DESIGN-series-time-zone.md.
//
// A series' start and end are typed and shown on the clock it repeats on: the
// zone its stored name names, or UTC (`cal_core::series_clock`). A single
// event, "only this one" and a series set to "repeat off" stay on the device's
// clock (the table under "Wo die Auswahl erscheint"). This module holds a pair
// of fields on either clock, and the rules that keep them predictable:
//
// - A field nobody typed in keeps the instant it shows: the stored one, to the
//   second, even in the second copy of a doubled hour, and a save writes
//   exactly that. Moving the fields to another clock keeps it as well, so a
//   switch away and back returns the starting values.
// - A typed time reads once, and takes the earlier instant where the clock
//   shows it twice. On a zone's clock it has no instant where the clock skips
//   it: the answer is a gap carrying the parts of the message, not a guess. The
//   device's clock keeps today's reading, where the runtime moves a skipped
//   time forward.
// - Where both edges move to another clock and either names no instant, both
//   move as typed, and stay so on the way back until someone changes either.
//   An edge that moves alone keeps its own instant where it names one.
// - Moving the start moves the end by the same elapsed time (decision 102a).
//   The end is then read from an instant, so it never lands in a gap by itself;
//   an end typed into a gap stays there until the person changes it.
//
// Each edge stands on a clock of its own (DESIGN-event-time-zone.md, E7):
// the start on the zone of the event's start, the end on the zone of its end.
// Until stage 2 of that design the editors put both on one clock.
//
// The core reads a zone's clock (`shared/wallClock.ts`), with the tzdata the
// adapters write with. This runtime's Date reads the device's clock, as
// `eventDateTime.ts` does. An all-day event's dates are the device's days on
// every clock (decision 48a), so they stay with `eventDateTime.ts`.
//
// Pure: nothing here reads an editor's state or the device's zone; the caller
// passes what a function needs. The editors start using it in stages 10 and 12.

import { combine, dateInput, timeInput } from './eventDateTime';
import type { KeepMode } from './generated/KeepMode';
import { zoneUsableHere } from './recurrence';
import { canonicalZone, seriesClockZone } from './seriesClock';
import { instantOf, wallOf } from './wallClock';

/** The clock a field stands on: the device's, or a zone's. A zone's clock
 *  carries the name the event stores, or `null`; the core reads that name as
 *  a zone or as UTC. */
export type FieldClock = { kind: 'device' } | { kind: 'zone'; tzid: string | null };

/** The device's clock. */
export const DEVICE_CLOCK: FieldClock = { kind: 'device' };

/** The clocks of a pair of fields, one for each edge. */
export interface EdgeClocks {
  start: FieldClock;
  end: FieldClock;
}

/** Both edges on `clock`. */
export function bothOn(clock: FieldClock): EdgeClocks {
  return { start: clock, end: clock };
}

/** Whether two clocks are the same clock, as the fields hold them: the
 *  device's, or a zone under the same stored name. */
export function sameFieldClock(a: FieldClock, b: FieldClock): boolean {
  if (a.kind === 'device' || b.kind === 'device') return a.kind === b.kind;
  return a.tzid === b.tzid;
}

/** The clocks a pair of fields stands on. */
export function clocksOf(fields: ClockFields): EdgeClocks {
  return { start: fields.startClock, end: fields.endClock };
}

/** One date-and-time field. */
export interface ClockField {
  /** `YYYY-MM-DD` on the field's clock. */
  date: string;
  /** `HH:MM` on the field's clock. */
  time: string;
  /** The instant the field shows while nobody types in it: the stored one,
   *  verbatim, or the one a move gave it. `null` once the field was typed in. */
  at: string | null;
  /** Set on values carried from another clock as typed, because the pair named
   *  no instant there ({@link keepingInstants}). They move on as typed, so a
   *  switch away and back returns them. A change in either field of the pair
   *  clears it on both. */
  carried?: true;
}

/** A start and an end, each on its own clock. */
export interface ClockFields {
  startClock: FieldClock;
  endClock: FieldClock;
  start: ClockField;
  end: ClockField;
}

/** The instant a field names. */
export type FieldInstant =
  /** An instant: the one the field holds, or the reading of what was typed. */
  | { kind: 'at'; at: string }
  /** The typed time does not exist on the field's clock, a zone's, which
   *  skips it on that date: the parts of „{Zeit} gibt es am {Datum} in {Uhr} nicht“, and
   *  the offsets in seconds east of UTC before and after the change. */
  | {
      kind: 'gap';
      date: string;
      time: string;
      /** The canonical zone. UTC never skips a time, so it is never `null`
       *  here, but it is typed as the core answers it. */
      clock: string | null;
      offsetBefore: number;
      offsetAfter: number;
    }
  /** The field is not (yet) a date and a time of day. */
  | { kind: 'unreadable' };

/** The keys of the four fields, as the editors name them. */
export type ClockFieldKey = 'startDate' | 'startTime' | 'endDate' | 'endTime';

const UNREADABLE_FIELD: ClockField = { date: '', time: '', at: null };

/** A field showing the instant `at` on `clock`, and holding it. A text that
 *  names no instant gives empty fields that hold nothing. */
export function fieldAt(at: string, clock: FieldClock): ClockField {
  if (clock.kind === 'device') {
    const instant = new Date(at);
    if (Number.isNaN(instant.getTime())) return UNREADABLE_FIELD;
    return { date: dateInput(instant), time: timeInput(instant), at };
  }
  const wall = wallOf(at, clock.tzid);
  if (wall === null || wall.date === undefined || wall.time === undefined) {
    return UNREADABLE_FIELD;
  }
  return { date: wall.date, time: wall.time, at };
}

/** Fields showing a stored start on `startClock` and its end on `endClock`
 *  (the start's clock where none is given), holding both. */
export function fieldsAt(
  start: string,
  end: string,
  startClock: FieldClock,
  endClock: FieldClock = startClock,
): ClockFields {
  return { startClock, endClock, start: fieldAt(start, startClock), end: fieldAt(end, endClock) };
}

/** The instant `field` names on `clock`. */
export function fieldInstant(field: ClockField, clock: FieldClock): FieldInstant {
  if (field.at !== null) return { kind: 'at', at: field.at };
  if (clock.kind === 'device') {
    const typed = combine(field.date, field.time, false);
    return typed === null ? { kind: 'unreadable' } : { kind: 'at', at: typed.toISOString() };
  }
  const answer = instantOf(field.date, field.time, clock.tzid);
  const wall = answer?.wall;
  if (answer === null || wall === undefined) return { kind: 'unreadable' };
  if (wall.reading === 'gap') {
    return {
      kind: 'gap',
      date: field.date,
      time: field.time,
      clock: answer.clock,
      offsetBefore: wall.offsetBefore,
      offsetAfter: wall.offsetAfter,
    };
  }
  // Once, or twice: a typed time takes the earlier instant, which `at` is.
  return { kind: 'at', at: wall.at };
}

/** The values alone: what a field is once someone types in it. */
function typedValues(field: ClockField): ClockField {
  return { date: field.date, time: field.time, at: null };
}

/** The part of a held instant below the minute its field shows on `clock`,
 *  in ms: the seconds of a stored instant, or of a zone's old offset (Paris
 *  kept +00:09:21 until 1911). */
function belowTheMinute(at: string, ms: number, clock: FieldClock): number {
  const millis = ((ms % 1000) + 1000) % 1000;
  if (clock.kind === 'device') return new Date(ms).getSeconds() * 1000 + millis;
  return (wallOf(at, clock.tzid)?.second ?? 0) * 1000 + millis;
}

/**
 * The milliseconds a field stands for, or `null` when it is no date and time:
 * its instant, and for a time the clock skips the instant it would read with
 * the offset from before the change, as RFC 5545 reads it and as the device's
 * runtime moves it. A save still refuses such a time; the end only measures
 * against it, and the desktop editor notes the start a rule was set at by it.
 */
export function fieldMs(field: ClockField, clock: FieldClock): number | null {
  const named = fieldInstant(field, clock);
  if (named.kind === 'unreadable') return null;
  if (named.kind === 'gap') {
    const [y, m, d] = named.date.split('-').map(Number);
    const [hh, mm] = named.time.split(':').map(Number);
    return Date.UTC(y, m - 1, d, hh, mm) - named.offsetBefore * 1000;
  }
  const ms = Date.parse(named.at);
  return Number.isNaN(ms) ? null : ms;
}

/**
 * {@link fieldMs} on the minute the field shows, for moving the end: a held
 * instant counts without the seconds its field does not show, in its own copy
 * of a doubled hour. This is what `applyDateTimeChange` measures on the
 * device's clock.
 */
function shownMs(field: ClockField, clock: FieldClock): number | null {
  const ms = fieldMs(field, clock);
  if (ms === null || field.at === null) return ms;
  return ms - belowTheMinute(field.at, ms, clock);
}

/** The field showing `ms` on `clock` and holding it, or `null` where that
 *  is off the calendar either reads. */
function heldAt(ms: number, clock: FieldClock): ClockField | null {
  const instant = new Date(ms);
  if (Number.isNaN(instant.getTime())) return null;
  const field = fieldAt(instant.toISOString(), clock);
  return field.at === null ? null : field;
}

/** The field showing `at` verbatim on `clock`, or `null` where that clock
 *  cannot read it (off the calendar it reads). */
function shownOn(at: string, clock: FieldClock): ClockField | null {
  const field = fieldAt(at, clock);
  return field.at === null ? null : field;
}

/** The field as it was, without the mark of values carried as typed. */
function uncarried(field: ClockField): ClockField {
  return field.carried ? typedValues(field) : field;
}

/**
 * The fields with one value changed to `value`, which the person typed or
 * picked. The changed field stops holding an instant. A value equal to the one
 * shown changes nothing, so a picker confirmed without a change keeps a stored
 * instant to the second. A change in either field ends a carry for both
 * ({@link keepingInstants}): the person has now set the pair on these clocks.
 * Each field is read on its own edge's clock.
 *
 * - A changed start moves the end by the same elapsed time (decision 102a),
 *   measured on the minutes each field shows on its own clock, and the end
 *   holds the instant it moved to, shown on its clock. A start its clock skips
 *   moves it as the offset from before the change reads it, so the duration
 *   holds once the start is corrected. An end that names no instant (typed
 *   into a gap, or half a value) stays as it is, and so does one that would
 *   move off the calendar.
 * - A changed end only resizes the event, but never ends before the start's
 *   instant, seconds included: an end before it becomes the start, shown on
 *   the end's clock. Where the start's clock skips the start, the end holds the
 *   instant the start would read with the offset from before the change, so it
 *   does not land in the gap itself.
 *
 * As `applyDateTimeChange` does for the device's clock today.
 */
export function changeClockField(
  fields: ClockFields,
  key: ClockFieldKey,
  value: string,
): ClockFields {
  const side = key === 'startDate' || key === 'startTime' ? 'start' : 'end';
  const part = key === 'startDate' || key === 'endDate' ? 'date' : 'time';
  if (fields[side][part] === value) return fields;
  const typed: ClockField = { ...typedValues(fields[side]), [part]: value };
  const { startClock, endClock } = fields;

  if (side === 'start') {
    const next: ClockFields = { startClock, endClock, start: typed, end: uncarried(fields.end) };
    if (fieldInstant(fields.end, endClock).kind !== 'at') return next;
    const before = shownMs(fields.start, startClock);
    const after = shownMs(typed, startClock);
    const end = shownMs(fields.end, endClock);
    if (before === null || after === null || end === null) return next;
    const moved = heldAt(end + (after - before), endClock);
    if (moved !== null) next.end = moved;
    return next;
  }

  const start = uncarried(fields.start);
  const startMs = fieldMs(start, startClock);
  const endMs = fieldMs(typed, endClock);
  if (startMs !== null && endMs !== null && endMs < startMs) {
    const named = fieldInstant(start, startClock);
    const atStart =
      named.kind !== 'at'
        ? heldAt(startMs, endClock)
        : sameFieldClock(startClock, endClock)
          ? { ...start }
          : shownOn(named.at, endClock);
    if (atStart !== null) return { startClock, endClock, start, end: atStart };
  }
  return { startClock, endClock, start, end: typed };
}

/**
 * The fields with the edges `to` names moved to the clock it gives them,
 * keeping the instants they name. This is how anything stored changes clocks
 * (a whole series, an event that becomes a series here, "repeat off"): the
 * fields show the same moment on the new clock and hold it, so moving back
 * shows exactly what was there before. An edge `to` leaves out stays as it
 * is, on its clock.
 *
 * Where both edges move and either names no instant (a time its clock skips,
 * or half a value), both keep their values as typed, carried: the pair has no
 * moment to keep, and moving only one of them by its instant would put the
 * end on another day than the start. Carried values move on as typed, so
 * switching back returns them, gap and all ("Wiederholung aus" in
 * DESIGN-series-time-zone.md keeps such values the same way). Both are
 * carried or neither: a change in either field ends the carry for the pair
 * ({@link changeClockField}), and from then on it moves by its instants
 * again.
 *
 * An edge that moves alone keeps its own instant where it names one, whatever
 * the other edge names: the edges stand on two clocks anyway, and a stored
 * edge keeps its moment (DESIGN-event-time-zone.md, "Die Bedienung"). Only an
 * edge that names no instant itself moves as typed, carried.
 */
export function keepingInstants(fields: ClockFields, to: Partial<EdgeClocks>): ClockFields {
  const carry = (field: ClockField): ClockField => ({ ...typedValues(field), carried: true });
  const start = fieldInstant(fields.start, fields.startClock);
  const end = fieldInstant(fields.end, fields.endClock);
  const pairMoves = to.start !== undefined && to.end !== undefined;
  const pairNamesInstants = start.kind === 'at' && end.kind === 'at';
  const move = (field: ClockField, named: FieldInstant, clock: FieldClock | undefined): ClockField => {
    if (clock === undefined) return field;
    if (named.kind !== 'at' || (pairMoves && !pairNamesInstants)) return carry(field);
    return field.carried ? field : fieldAt(named.at, clock);
  };
  return {
    startClock: to.start ?? fields.startClock,
    endClock: to.end ?? fields.endClock,
    start: move(fields.start, start, to.start),
    end: move(fields.end, end, to.end),
  };
}

/**
 * The fields with the edges `to` names moved to the clock it gives them,
 * keeping their values: what was typed for a new event now applies on the new
 * clock. Nothing on a moved edge is held any more, so its values are read
 * again on its new clock, and one that clock skips is a gap at once. An edge
 * `to` leaves out stays as it is.
 */
export function keepingWallTimes(fields: ClockFields, to: Partial<EdgeClocks>): ClockFields {
  return {
    startClock: to.start ?? fields.startClock,
    endClock: to.end ?? fields.endClock,
    start: to.start ? typedValues(fields.start) : fields.start,
    end: to.end ? typedValues(fields.end) : fields.end,
  };
}

/**
 * The fields on `clocks`, in one call: an edge whose clock differs moves to
 * the one given, keeping its instant or its typed values as `keep` says
 * (`instants` where not given); an edge already on its clock stays as it is.
 * Where both differ, they move as a pair ({@link keepingInstants}). Where
 * neither does, the same fields come back, so what depends on them does not
 * run again.
 */
export function onEdgeClocks(fields: ClockFields, clocks: EdgeClocks, keep: KeepMode = 'instants'): ClockFields {
  const to: Partial<EdgeClocks> = {};
  if (!sameFieldClock(fields.startClock, clocks.start)) to.start = clocks.start;
  if (!sameFieldClock(fields.endClock, clocks.end)) to.end = clocks.end;
  if (to.start === undefined && to.end === undefined) return fields;
  return keep === 'instants' ? keepingInstants(fields, to) : keepingWallTimes(fields, to);
}

/**
 * Whether `clock` reads every instant as the device does, so the fields need
 * no clock in their names and no hint after them. `deviceZone` is the zone as
 * the runtime reports it (`Intl.DateTimeFormat().resolvedOptions().timeZone`),
 * `null` when it reports none.
 *
 * Compared by canonical name, because V8 reports old names such as
 * `Asia/Calcutta`. A series on UTC matches a device on one of tzdata's names
 * for UTC. A device reporting a name tzdata does not know matches no series.
 */
export function sameClockAsDevice(clock: FieldClock, deviceZone: string | null): boolean {
  if (clock.kind === 'device') return true;
  if (deviceZone === null) return false;
  const device = canonicalZone(deviceZone);
  if (device === null) return false;
  const zone = seriesClockZone(clock.tzid);
  if (zone === null) return seriesClockZone(deviceZone) === null;
  return canonicalZone(zone) === device;
}

/** The clock a timed series' fields stand on here, and the zone it stores when
 *  this device cannot use it. */
export interface SeriesFieldClock {
  clock: FieldClock;
  /** The stored name of a zone the core reads but this device's `Intl`
   *  refuses (old Android zone data). The views then show the series on UTC,
   *  so its fields stand on UTC too, and changed times cannot be saved.
   *  `null` when the device can use the zone, or the series is on UTC. */
  unusable: string | null;
}

/**
 * The clock the fields of a timed series storing `tzid` stand on, on this
 * device: the series' own clock, or UTC where this device cannot use its zone
 * ("Eine gespeicherte Zone, die Intl auf diesem Gerät ablehnt"). It says so
 * rather than falling back without a word. An all-day series stands on the
 * device's days (decision 48a) and does not ask.
 */
export function seriesFieldClock(tzid: string | null | undefined): SeriesFieldClock {
  const zone = seriesClockZone(tzid);
  if (zone !== null && !zoneUsableHere(zone)) {
    return { clock: { kind: 'zone', tzid: null }, unusable: zone };
  }
  return { clock: { kind: 'zone', tzid: tzid ?? null }, unusable: null };
}
