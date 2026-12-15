// The start a repeat rule was set at, and the frame each scope reads it in
// (DESIGN-event-time-zone.md, 2g-2d; both editors since 2g-3d).
//
// A rule the user sets in the repeat field names the days the field showed:
// a later new date moves it from the start it was set at to the start the
// save writes (decision 197). That start is noted as the frame it was set in
// would write it (`RuleSetAt`), and read again in the frame the scope saves
// in (`ruleFramesOf`): "this and all following" from the occurrence's place,
// the whole series from its own start, the whole series opened from one of
// its occurrences from the series' start the edit of that occurrence gives
// it. Where no frame reads the rule (a start date or time half typed), the
// field shows it as noted, unmoved, and so are the parts it leaves to its
// start (`ruleStartDayOf`). "Nur dieser Termin" reads none either: it shows
// the series' rule as a line to read and changes no rule (H14), so a rule
// set in another scope keeps the start it was noted at for the way back.
//
// Nothing here reads an editor. The device only as the fields name it: a
// field on this device's clock, an all-day form's midnights, and the days a
// form of another kind than its series is read on.

import type { ClockField, ClockFields, FieldClock } from './clockFields';
import { fieldInstant } from './clockFields';
import { allDayWireEnd, toIso } from './eventDateTime';
import { seriesDayKey, seriesTimesFromOccurrenceEdit, seriesZoneOf } from './recurrence';
import { wallOf } from './wallClock';

/** The start the user set the repeat rule at: as the frame it was set in
 *  would write it (`at`), whether that frame was the series' own, read from
 *  one of its occurrences (`seriesFrame`), the form's own start then
 *  (`formStart`) and whether the form was all-day then (`allDay`). A frame
 *  that differs — the scope chosen in the form switched (2g-2d), or the
 *  series loaded since — reads the form's start it was noted at in its own
 *  way, as a form of the kind it was noted in, so the rule moves only by
 *  the days the form's start moved from the one it is noted at; so does the
 *  series "this and all following" rewrites from its first occurrence
 *  (`cutRuleSetAt`). Where no frame reads the rule (a start date or time
 *  half typed), the field shows it as noted, unmoved, the parts it derives
 *  from the start too (`ruleStartDayOf`): a rule changed there keeps the
 *  start it was noted at, or the opened one. "Nur dieser Termin" reads none
 *  and changes no rule (H14); the start stays noted for the way back. Read
 *  against a form of another kind than it was noted in, in this frame or
 *  another, the start keeps its kind: one noted while the form was all-day
 *  (this device's midnight) and read once it is timed again names the day
 *  before on a series' zone west of this device (TODO.md B14). Where the
 *  rule stands from another start than the one it is set at (`from`), it
 *  moves from that one once the form's start leaves the day of `at`: an
 *  answer for the tail of an occurrence its calendar changed sets it at the
 *  fields' start and from the occurrence's place in the series, as the
 *  frame without an answer reads that occurrence (`answeredRuleSetAt`). */
export interface RuleSetAt {
  at: string;
  formStart: string;
  seriesFrame: boolean;
  allDay: boolean;
  /** Where the rule moves from, where that is not `at`; read only in a
   *  frame of the kind it was set in. */
  from?: string;
}

/** The instant a field names, as the wire writes it; `null` where it names
 *  none (a time its clock skips, or half a value). */
export function wireInstant(field: ClockField, clock: FieldClock): string | null {
  const named = fieldInstant(field, clock);
  if (named.kind !== 'at') return null;
  const ms = Date.parse(named.at);
  return Number.isNaN(ms) ? null : new Date(ms).toISOString();
}

/** The start and end the form names, as the wire writes them: an all-day
 *  event's local midnights, its end exclusive; a timed one's instants. */
export function formInstants(
  fields: ClockFields,
  allDay: boolean,
): { start: string | null; end: string | null } {
  if (allDay) {
    return { start: toIso(fields.start.date, '', true), end: allDayWireEnd(fields.end.date) };
  }
  return {
    start: wireInstant(fields.start, fields.startClock),
    end: wireInstant(fields.end, fields.endClock),
  };
}

/** For the repeat rule's frame alone (`ruleFramesOf`): the instant a timed
 *  field names, and where its time is one the clock skips, that time read
 *  with the offset from before the change or after it, whichever falls on
 *  the date the field shows. The repeat field so moves the rule to the date
 *  shown, and a rule changed there is noted on that day, while the save
 *  still refuses the time. `null` where the field names no date and time. */
export function ruleFrameInstant(field: ClockField, clock: FieldClock): string | null {
  const at = wireInstant(field, clock);
  if (at !== null) return at;
  const named = fieldInstant(field, clock);
  if (named.kind !== 'gap' || clock.kind === 'device') return null;
  const [y, m, d] = named.date.split('-').map(Number);
  const [hh, mm] = named.time.split(':').map(Number);
  const wall = Date.UTC(y, m - 1, d, hh, mm);
  for (const offset of [named.offsetBefore, named.offsetAfter]) {
    const iso = new Date(wall - offset * 1000).toISOString();
    if (wallOf(iso, clock.tzid)?.date === named.date) return iso;
  }
  return null;
}

/** How a scope reads the rule: where it is moved from (`from`), the start
 *  the frame opened with (`opened`), whether the frame is the series' own,
 *  read from one of its occurrences (`seriesFrame`), and the start it writes
 *  for the form's start `at`, the form being `length` long and all-day or
 *  not (`writtenAt`). `length` is the form's own where its end names an
 *  instant, else `ownLength`. */
export interface RuleScopeFrame {
  from: string;
  opened: string;
  seriesFrame: boolean;
  writtenAt: (at: string, length: number, allDay: boolean) => string;
  ownLength: number;
}

/** The frame of a form whose start is the start it writes: "this and all
 *  following" from the occurrence's place `from`, opened at `opened`; the
 *  series itself from its own start. */
export function ownRuleScope(from: string, opened: string): RuleScopeFrame {
  return { from, opened, seriesFrame: false, writtenAt: (at) => at, ownLength: 0 };
}

/** What the whole series opened from one of its occurrences writes for its
 *  start: the edit of the occurrence's fields, `at` and `length` long, read
 *  against the occurrence as the answers left it and carried onto the
 *  series (`seriesTimesFromOccurrenceEdit`, 2g-2c). */
export interface SeriesFromOccurrence {
  /** The series the edit is carried onto: as the answers leave it
   *  (`seriesAsAnswered`), or, where "this and all following" from the
   *  first occurrence rewrites it, the series from that cut
   *  (`seriesFromCut`). */
  series: { start: string; end: string; recurrence?: unknown; tzid?: string | null };
  /** The occurrence as the answers leave it (`occurrenceAsAnswered`). */
  occurrence: { start: string; end: string };
  allDay: boolean;
  startClock: FieldClock;
}

/** The series' start an edit of the occurrence to `at`, `length` long,
 *  gives (`SeriesFromOccurrence`). */
export function seriesStartFromOccurrence(
  input: SeriesFromOccurrence,
  at: string,
  length: number,
): string {
  return seriesTimesFromOccurrenceEdit(
    input.series,
    seriesZoneOf(input.series),
    input.occurrence,
    { start: at, end: new Date(Date.parse(at) + length).toISOString() },
    input.allDay,
    input.startClock,
  ).start;
}

/** The start the rule was set at (`setAt`, read in the frame of "this and
 *  all following", `ruleSetAtIn`) where that scope from the first
 *  occurrence rewrites the whole series: read as a change to the series
 *  from its cut (`input`), as its start is, and as a form of the kind it
 *  was noted in (`RuleSetAt.allDay`), so a form made all-day since does not
 *  move it to this device's midnight. Whether its time of day is the
 *  occurrence's is read on the fields' clock; if it is, the series moves on
 *  its own clock by the days counted there. So where the fields stand on
 *  another clock than the series' (the phone's scope chosen in the form
 *  stood on this device's until 2g-3e), a start noted at the occurrence's
 *  time on that clock, past a clock change the two zones make on different
 *  dates, comes out an hour from the start noted, and the end an all-day
 *  form saves can then differ from the one its field shows. `null` where no
 *  rule was set. */
export function cutRuleSetAt(
  input: SeriesFromOccurrence,
  setAt: string | null,
  ruleSetAt: RuleSetAt | null,
  length: number,
): string | null {
  if (setAt === null || ruleSetAt === null) return setAt;
  return seriesStartFromOccurrence({ ...input, allDay: ruleSetAt.allDay }, setAt, length);
}

/** The frame of the whole series opened from one of its occurrences: from
 *  the series' own start, the form's start read as the start the edit of
 *  the occurrence gives the series. An end half typed keeps this frame: the
 *  edit then has the occurrence's own length (`ownLength`), and only its
 *  start decides the series' start. */
export function seriesRuleScope(input: SeriesFromOccurrence): RuleScopeFrame {
  return {
    from: input.series.start,
    opened: input.series.start,
    seriesFrame: true,
    writtenAt: (at, length, allDay) => seriesStartFromOccurrence({ ...input, allDay }, at, length),
    ownLength: Date.parse(input.occurrence.end) - Date.parse(input.occurrence.start),
  };
}

/** Where the rule is moved from and to in the scope's frame, read as the
 *  save will write it. */
export interface RuleFrame {
  from: string;
  opened: string;
  written: string;
  /** The form's own start, which `written` reads. */
  formStart: string;
  /** Whether `written` is the series' own start, read from an occurrence. */
  seriesFrame: boolean;
  /** Whether the form is all-day, as `written` reads it. */
  allDay: boolean;
  /** `RuleSetAt` as this frame writes it; `null` where it is not set. */
  setAt: string | null;
  /** Where the rule set at `setAt` moves from: `RuleSetAt.from` in a frame
   *  of the kind it was set in, else `setAt`; `null` where it is not set. */
  setFrom: string | null;
}

/** The rule's frame, and the start the rule is noted at, read in the
 *  scope's frame: `setAt`, or where nothing is noted the start the frame
 *  opened with (`noted`). */
export interface RuleFrames {
  /** `null` while the form's start names no instant. */
  frame: RuleFrame | null;
  noted: string;
}

/**
 * The rule's frame for a scope (`scope`, `null` where none reads the rule:
 * "Nur dieser Termin", or something new), the form's fields and kind, and
 * the start a rule was set at. A time the clock skips is read on the day the
 * field shows (`ruleFrameInstant`), so the field moves the rule there
 * meanwhile. The start the user set the rule at is read in the same frame
 * (`setAt`): as noted where it was noted in a frame of the same kind, else
 * the form's start it was noted at, read in this frame.
 */
export function ruleFramesOf(input: {
  scope: RuleScopeFrame | null;
  fields: ClockFields;
  allDay: boolean;
  ruleSetAt: RuleSetAt | null;
}): RuleFrames | null {
  const { scope, fields, allDay, ruleSetAt } = input;
  if (scope === null) return null;
  const { start: typed, end } = allDay
    ? formInstants(fields, true)
    : {
        start: ruleFrameInstant(fields.start, fields.startClock),
        end: ruleFrameInstant(fields.end, fields.endClock),
      };
  const start = typed && !Number.isNaN(Date.parse(typed)) ? typed : null;
  const length =
    start && end && !Number.isNaN(Date.parse(end))
      ? Date.parse(end) - Date.parse(start)
      : scope.ownLength;
  const setAt =
    ruleSetAt === null
      ? null
      : ruleSetAt.seriesFrame === scope.seriesFrame
        ? ruleSetAt.at
        : scope.writtenAt(ruleSetAt.formStart, length, ruleSetAt.allDay);
  const setFrom =
    ruleSetAt !== null && ruleSetAt.seriesFrame === scope.seriesFrame
      ? (ruleSetAt.from ?? setAt)
      : setAt;
  return {
    frame:
      start === null
        ? null
        : {
            from: scope.from,
            opened: scope.opened,
            written: scope.writtenAt(start, length, allDay),
            formStart: start,
            seriesFrame: scope.seriesFrame,
            allDay,
            setAt,
            setFrom,
          },
    noted: setAt ?? scope.opened,
  };
}

/** The start the user set the rule at, read in the frame the scope saves in;
 *  where no frame reads it, as it was set. */
export function ruleSetAtIn(frame: RuleFrame | null, ruleSetAt: RuleSetAt | null): string | null {
  return frame?.setAt ?? ruleSetAt?.at ?? null;
}

/** Where the rule the user set moves from, read in the frame the scope
 *  saves in (`RuleFrame.setFrom`); where no frame reads it, as it was set. */
export function ruleSetFromIn(frame: RuleFrame | null, ruleSetAt: RuleSetAt | null): string | null {
  return frame?.setFrom ?? ruleSetAt?.from ?? ruleSetAt?.at ?? null;
}

/** The start a rule changed now is set at: as the scope's frame writes it.
 *  Where no frame reads the rule (a start date or time half typed) the
 *  field shows it unmoved, as noted: it keeps the start it was noted at, or
 *  the one the form opened with (`opened`, of the kind `openedAllDay`),
 *  which a switch or a start named again reads in the scope's frame. */
export function notedRuleStart(
  frame: RuleFrame | null,
  ruleSetAt: RuleSetAt | null,
  opened: string,
  openedAllDay: boolean,
): RuleSetAt {
  if (frame) {
    return {
      at: frame.written,
      formStart: frame.formStart,
      seriesFrame: frame.seriesFrame,
      allDay: frame.allDay,
    };
  }
  return ruleSetAt ?? { at: opened, formStart: opened, seriesFrame: false, allDay: openedAllDay };
}

/** The start an answer of the core sets the rule at: the answer's start
 *  (`answered`), as the frame the form stands in writes it, with the form's
 *  start the answer left (`fields`). Where the fields keep a start of their
 *  own (`ownStart`) — the tail of an occurrence its calendar changed, asked
 *  at its place in the series while the occurrence keeps its time (K8,
 *  95a) — it is set at the fields' start and moves from the answer's, as
 *  the frame without an answer reads that occurrence (`ownRuleScope` from
 *  its place, opened at its own start): the rule then moves only once the
 *  date leaves the fields' day, and from that place. */
export function answeredRuleSetAt(
  answered: string,
  fields: ClockFields,
  allDay: boolean,
  seriesFrame: boolean,
  ownStart = false,
): RuleSetAt {
  const formStart = formInstants(fields, allDay).start ?? answered;
  return ownStart
    ? { at: formStart, from: answered, formStart, seriesFrame, allDay }
    : { at: answered, formStart, seriesFrame, allDay };
}

/**
 * The day the repeat field derives the parts a rule leaves to its start
 * from (a monthly or yearly day it does not name, the end it offers), read
 * as a frame reads days (`movedTailRule`): on the series' clock (`zone`), or
 * on this device's days where the form's kind is not the series'. The
 * form's start date (`fieldsDate`) where the rule is written from it, and
 * where no scope frames a rule (`frames` null: a new event, a single
 * without one, "Nur dieser Termin", which shows no repeat field, H14); the
 * series' own start where the whole series opened from an occurrence writes
 * it there; and where the fields name no start a frame reads (a start half
 * typed) the start the rule is noted at, read in the scope's frame
 * (`frames.noted`). So those parts stay unmoved with the rest of it, and a
 * change writes them at the start the save moves the rule from.
 */
export function ruleStartDayOf(input: {
  frames: RuleFrames | null;
  fieldsDate: string;
  allDay: boolean;
  seriesAllDay: boolean;
  zone: string | null;
}): string {
  const { frames, allDay, seriesAllDay, zone } = input;
  if (frames === null) return input.fieldsDate;
  const dayOf = (at: string) =>
    allDay === seriesAllDay ? seriesDayKey(at, zone, seriesAllDay) : seriesDayKey(at, null, true);
  const { frame } = frames;
  if (frame !== null) return frame.seriesFrame ? dayOf(frame.written) : input.fieldsDate;
  return dayOf(frames.noted);
}
