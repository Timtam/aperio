// Splitting a series at one of its occurrences ("this and all following"), as the
// editors and the carry to other calendars ask the core for it
// (`cal_core::series_split`, `series_tail`, `occurrence_pairs`): the rules are there.
//
// What is written, and in which order, is the host's (`split_series`).

import { localDateKey } from './dateKey';
import { coreRule } from './core';
import { formatLongDay } from './intlNames';
import type { GivenRow } from './generated/GivenRow';
import type { SeriesReach } from './generated/SeriesReach';
import type { RuleField } from './generated/RuleField';
import type { SeriesSplitPlan } from './generated/SeriesSplitPlan';
import type { TailSeries } from './generated/TailSeries';
import type { RecurringEventLike } from './recurrence';
import {
  givenClock,
  givenRow,
  instant,
  isExpandedOccurrence,
  localTimeZone,
  overrideIdFor,
  overrideRecurrenceIso,
  overrideSeriesId,
  deviceZoneName,
  seriesZoneOf,
} from './recurrence';
import { deviceDefaultZone, deviceZoneFacts } from './eventZoneForm';
import type { EventZoneCalendar } from './generated/EventZoneCalendar';
import type { PickedZone } from './generated/PickedZone';
import { movedSlots, type SlotMove } from './seriesClock';
import { zoneMoveOf, type SeriesLike, type ZoneAnswer, type ZoneMove } from './seriesZoneForm';
import type { SeriesShift, ShiftRefusal } from './seriesShift';

export type { SeriesSplitPlan } from './generated/SeriesSplitPlan';
export type { TailRecurrence } from './generated/TailRecurrence';
export type { TailSeries } from './generated/TailSeries';

/** The least a master needs for its series to be split. */
export interface SplittableEvent extends RecurringEventLike {
  all_day: boolean;
}

/** The series keeps a head: at least one occurrence before the cutoff. */
export type SeriesCutPlan = SeriesSplitPlan & { kind: 'cut' };

/** Nothing the calendar shows lies before the cutoff: all of the series is meant. */
export type WholeSeriesPlan = SeriesSplitPlan & { kind: 'whole' };

export type { SeriesReach } from './generated/SeriesReach';

/**
 * The rows of one series besides its master, and how far the host's cache
 * reaches: past it, a row the provider keeps may simply not be here.
 */
export interface SeriesRows<E> {
  rows: E[];
  reach: SeriesReach;
}

/** What a host is asked for the rows of a series. */
export interface SeriesRowsRequest {
  calendar_id: string;
  series_id: string;
}

/** A series to be written anew, read whole by the host: its own row and
 *  every changed or cancelled occurrence, all under the id it was asked by. */
export interface WholeSeries<E> {
  series: E;
  rows: E[];
  /**
   * It is what Aperio last read of the series: its provider cannot be asked now,
   * and the move it is read for can wait. That brings this along.
   */
  kept?: KeptSeries<E> | null;
}

/** A series and its rows as their provider had them when Aperio last read them,
 *  without what you changed since. That comes as `yours`. Only the host looks into
 *  it. */
export interface KeptSeries<E> {
  series: E;
  rows: E[];
  yours?: E[];
}

/**
 * The rows of this series the provider keeps besides the master — its changed
 * and its cancelled occurrences — that the plan needs to know what is shown
 * before the cutoff (decision 125), and how far they reach.
 *
 * Read by the series' id through the caller's own `getSeriesRows`, whatever
 * their dates. A master without a rule has no such rows and is not read. A
 * read that fails throws: guessing "nothing there" would delete or rewrite a
 * series whose earlier occurrences are on screen.
 */
export async function readSeriesRows<
  E extends RecurringEventLike,
  M extends SplittableEvent & { calendar_id: string },
>(
  master: M,
  getSeriesRows: (request: SeriesRowsRequest) => Promise<SeriesRows<E>>,
): Promise<SeriesRows<E>> {
  if (!master.recurrence?.rrule) return { rows: [], reach: { kind: 'complete' } };
  return getSeriesRows({ calendar_id: master.calendar_id, series_id: master.id });
}

/**
 * Where the slots of a stored series' changed and cancelled occurrences
 * (`rows`, as `readSeriesRows` gives them) stand once a zone answer moved the
 * series onto `toTzid` (`null` for UTC) by `movedMinutes` in wall time (95a):
 * the core's `movedSlots`, from the series as stored. Rows that name no slot
 * are not asked about; a start that names no instant moves nothing.
 */
export function zoneSlotMoves(
  stored: RecurringEventLike,
  rows: readonly RecurringEventLike[],
  toTzid: string | null,
  movedMinutes: number,
  endsByDate: boolean,
): SlotMove[] {
  const rrule = stored.recurrence?.rrule;
  if (!rrule) return [];
  const slots = rows
    .map((row) => overrideRecurrenceIso(row))
    .filter((slot): slot is string => slot !== null);
  if (slots.length === 0) return [];
  return (
    movedSlots({
      rrule,
      start: stored.start,
      fromTzid: seriesZoneOf(stored),
      toTzid,
      endsByDate,
      movedMinutes,
      slots,
    }) ?? []
  );
}

/**
 * `rows` with each row whose slot a move names (compared as instants) standing
 * in for the slot the move gives, written as the adapters write a slot
 * (`overrideIdFor`); every other row as it was. A whole-series save that
 * changed the zone and then the date (95a, "Zone, dann Datum") reads the
 * series' rows through it before `planSeriesSplit`, so a changed occurrence
 * is matched to its occurrence on the new clock and not read as a deletion.
 */
export function rowsWithMovedSlots<E extends RecurringEventLike>(
  rows: readonly E[],
  moves: readonly SlotMove[],
): E[] {
  return rows.map((row) => {
    const slot = Date.parse(overrideRecurrenceIso(row) ?? '');
    const series = overrideSeriesId(row);
    if (!Number.isFinite(slot) || series === null) return row;
    const move = moves.find((m) => Date.parse(m.from) === slot);
    return move === undefined ? row : { ...row, id: overrideIdFor(series, move.to) };
  });
}

/** The changed occurrences of a series, by what a new series that cannot take them shows
 *  in their place: the occurrence at its usual time (`within`), or nothing. */
export interface ChangedOccurrences<E> {
  within: E[];
  outside: E[];
}

/** The occurrences of this series that were changed on their own and still take place, of
 *  its rows. `master` carries the rule the new series is written with. */
export function changedOccurrences<E extends RecurringEventLike>(
  master: RecurringEventLike,
  rows: readonly E[],
): ChangedOccurrences<E> {
  const answer = coreRule('changed_occurrences', givenRow(master), given(rows), localTimeZone());
  const named = (which: number[]) => which.map((at) => rows[at]);
  return { within: named(answer.within), outside: named(answer.outside) };
}

function given(rows: readonly RecurringEventLike[]): GivenRow[] {
  return rows.map(givenRow);
}

/** A plan with its instants as the frontends write them. */
function asPlanned(plan: SeriesSplitPlan): SeriesSplitPlan {
  return {
    ...plan,
    tail: { ...plan.tail, exceptions: plan.tail.exceptions.map(instant) },
    deleted: plan.deleted.map(instant),
    standing: plan.standing.map(instant),
  };
}

/** What cutting `master` at `cutoffIso` does; `rows` are its own rows besides it
 *  (`readSeriesRows`). `null` for an event that does not repeat, or a cutoff that is no
 *  moment: never edit the whole series then, that moves every occurrence. */
export function planSeriesSplit(
  master: SplittableEvent,
  cutoffIso: string,
  rows: readonly RecurringEventLike[],
): SeriesSplitPlan | null {
  if (!Number.isFinite(Date.parse(cutoffIso))) return null;
  const plan = coreRule(
    'plan_series_split',
    givenRow(master),
    cutoffIso,
    given(rows),
    localTimeZone(),
  );
  return plan && asPlanned(plan);
}

/**
 * The rule of "this and all following" cannot move with its new date (decision 193).
 * Thrown before anything is written; the surface says why, using `reason`, and the user
 * chooses the repeat themselves or changes only the one occurrence.
 */
export class TailShiftRefusedError extends Error {
  constructor(readonly reason: ShiftRefusal) {
    super(`the repeat rule cannot move with the new date or time: ${reason}`);
    this.name = 'TailShiftRefusedError';
  }
}

/** A rule of "this and all following", and where its start went. */
export interface TailRuleMove {
  rrule: string;
  /** The clock the series repeats on, and whether its calendar stores a series' end as a
   *  date (`endsByDateOf`). */
  series: { tzid?: string | null; all_day: boolean; endsByDate: boolean };
  /** The occurrence the rule names first: the cut, or the start it was set at. */
  from: string;
  /** The start the edit is read against. */
  opened: string;
  /** The start and the kind being written. */
  tail: { start: string; all_day: boolean };
  /** The target calendar's facts about zones, for a series that gets a time of day here. */
  calendar?: EventZoneCalendar | null;
  /** The zone it starts in then, where the editor's core names it; `calendar`'s default
   *  where not given. */
  zone?: string | null;
}

/** The zone a series starts in that gets a time of day by this edit; `null` for UTC, and
 *  for one that gets none. */
function timedZone(
  wasAllDay: boolean,
  isAllDay: boolean,
  calendar: EventZoneCalendar | null | undefined,
  named: string | null | undefined,
): string | null {
  if (!wasAllDay || isAllDay) return null;
  if (named !== undefined) return named;
  return deviceDefaultZone(calendar ?? null, deviceZoneFacts(deviceZoneName(), [])).zone;
}

/** The rule "this and all following" writes when its start moved, or why it cannot. */
export function movedTailRule(move: TailRuleMove): SeriesShift {
  const { rrule, series, from, opened, tail } = move;
  return coreRule('moved_rule', {
    rrule,
    clock: givenClock(series.tzid, series.all_day),
    ends_by_date: series.endsByDate,
    from,
    opened,
    to: { start: tail.start, all_day: tail.all_day },
    timed_zone: timedZone(series.all_day, tail.all_day, move.calendar, move.zone),
  });
}

/**
 * The repeat and the zones of the series written from the cutoff on: the new series of a
 * split, or the series itself when it is rewritten whole. Spread into the write as it is.
 * Throws {@link TailShiftRefusedError} where its rule cannot move with the start.
 */
export function tailSeriesFor(input: {
  master: SplittableEvent;
  cutoffIso: string;
  plan: SeriesSplitPlan;
  tail: { start: string; all_day: boolean };
  /** The start the edit is read against. Without it the rule stays where it is. */
  opened?: string;
  /** The repeat field, which only an editor passes. */
  rule?: Omit<RuleField, 'touched'> & { touched?: boolean };
  /** The whole series, rewritten from its own start (`cutoffIso`, 198). */
  whole?: boolean;
  calendar?: EventZoneCalendar | null;
  zone?: string | null;
  /** Whether the master's own calendar stores a series' end as a date (`endsByDateOf`). */
  endsByDate: boolean;
  /** Whether the series is written to another calendar than the master's. */
  intoAnotherCalendar?: boolean;
}): TailSeries {
  const { master, tail, rule } = input;
  const answer = coreRule(
    'tail_series',
    {
      master: givenRow(master),
      end_tzid: master.end_tzid ?? null,
      plan: input.plan,
      cut: input.cutoffIso,
      to: { start: tail.start, all_day: tail.all_day },
      opened: input.opened ?? null,
      rule: rule ? { ...rule, touched: rule.touched === true } : null,
      whole: input.whole === true,
      timed_zone: timedZone(master.all_day, tail.all_day, input.calendar, input.zone),
      ends_by_date: input.endsByDate,
      elsewhere: input.intoAnotherCalendar === true,
    },
    localTimeZone(),
  );
  if (answer.outcome === 'refused') throw new TailShiftRefusedError(answer.reason);
  const { recurrence, ...zones } = answer.series;
  return {
    ...zones,
    recurrence: recurrence && {
      ...recurrence,
      exceptions: recurrence.exceptions.map(instant),
    },
  };
}

/** A plan for a NEW series (decision 224): it owns no rows, so no exception stays because
 *  a row stands in for it. */
export function asNewSeries<P extends SeriesSplitPlan>(plan: P): P {
  return { ...plan, standing: [] };
}

/**
 * The recurrence a whole series is written with as a new series: moved to another
 * calendar, or copied. `master` is the series' own row and `rows` its rows besides it; for
 * the row of one occurrence every occurrence changed elsewhere would read as deleted, so
 * that throws. `endsByDate` is about the calendar it comes from.
 */
export function newSeriesRecurrence<E extends SplittableEvent>(
  master: E,
  rows: readonly RecurringEventLike[],
  endsByDate: boolean,
): E['recurrence'] {
  if (!master.recurrence?.rrule) return master.recurrence;
  if (isExpandedOccurrence(master) || overrideSeriesId(master) !== null) {
    throw new Error(`newSeriesRecurrence needs the series' own row, not ${master.id}`);
  }
  const written = coreRule(
    'new_series_recurrence',
    givenRow(master),
    given(rows),
    endsByDate,
    localTimeZone(),
  );
  return (
    written && {
      ...master.recurrence,
      rrule: written.rrule,
      exceptions: written.exceptions.map(instant),
    }
  );
}

/** `master` with the times and the repeat of a series the core names. */
function repeating<E extends SplittableEvent & { end: string }>(
  master: E,
  series: { start: string; end: string; rrule: string; exceptions: string[]; tzid: string | null },
): E {
  return {
    ...master,
    start: instant(series.start),
    end: instant(series.end),
    recurrence: {
      ...master.recurrence,
      rrule: series.rrule,
      exceptions: series.exceptions.map(instant),
    },
    tzid: series.tzid,
  };
}

/** The series as it stands from the cutoff on, before anything is changed. */
export function seriesFromCut<E extends SplittableEvent & { end: string }>(
  master: E,
  plan: SeriesSplitPlan,
  cutoffIso: string,
): E {
  return repeating(master, coreRule('series_from_cut', givenRow(master), plan, cutoffIso));
}

/**
 * "This and all following" after a zone answer: the tail as a series of its own on the
 * clock the answer chose, and the plan it is written by. `undefined` where the rule's
 * clock did not change (`ruleClock` null): the tail is written as before.
 *
 * The editors hand `series` to `tailSeriesFor` as the master, its start as the cutoff and
 * as the start the edit is read against, with `whole`; the head is still cut by the
 * split's own plan. Throws where the moved tail cannot be planned: written on the old
 * clock instead, it would stand where nobody put it.
 */
export function answeredTail<E extends SplittableEvent & { end: string }>(input: {
  master: E;
  plan: SeriesSplitPlan;
  cutoffIso: string;
  /** The series' own rows besides the master (`readSeriesRows`). */
  rows: readonly RecurringEventLike[];
  answer: ZoneAnswer | null;
  ruleClock: PickedZone | null;
  /** Whether the series' own calendar stores a series' end as a date. */
  endsByDate: boolean;
  /** The answer's rule counts its COUNT from the cut already, as a copy's does. */
  answerFromCut?: boolean;
}): { series: E; plan: WholeSeriesPlan } | undefined {
  const { master, plan, cutoffIso, rows, answer, ruleClock, endsByDate, answerFromCut } = input;
  if (ruleClock === null || !master.recurrence?.rrule) return undefined;
  const { tzid } = ruleClock;
  const tail = coreRule(
    'answered_tail',
    {
      master: givenRow(master),
      rows: given(rows),
      plan,
      cut: cutoffIso,
      tzid,
      answer: answer && {
        start: answer.start,
        rrule: answer.rrule,
        movedMinutes: answer.movedMinutes,
      },
      counts_from_cut: answerFromCut === true,
      ends_by_date: endsByDate,
    },
    localTimeZone(),
  );
  if (tail?.plan.kind !== 'whole') {
    throw new Error(`the tail of ${master.id} cannot be planned on its new clock`);
  }
  return {
    series: { ...repeating(master, tail.series), end_tzid: tzid },
    plan: asPlanned(tail.plan) as WholeSeriesPlan,
  };
}

/**
 * How "this and all following" moved the series' tail onto another clock, for the carry
 * to its copies (`zoneMoveOf` for a whole series): the tail as stored and as saved. `null`
 * where its clock did not change or no answer was given.
 */
export function tailZoneMove<E extends SplittableEvent & { end: string }>(input: {
  master: E;
  plan: SeriesSplitPlan;
  cutoffIso: string;
  /** The tail as written: its start, end, rule and zones. */
  saved: SeriesLike;
  answer: ZoneAnswer | null;
}): ZoneMove | null {
  const { master, plan, cutoffIso, saved, answer } = input;
  return zoneMoveOf(seriesFromCut(master, plan, cutoffIso), saved, answer);
}

/** When the first occurrence of this event starts that is not over at `fromIso`; `null`
 *  where nothing is left of it, which is told to the user. */
export function firstOccurrenceFrom(
  master: SplittableEvent,
  fromIso: string,
  rows: readonly RecurringEventLike[],
): string | null {
  if (!Number.isFinite(Date.parse(fromIso))) return null;
  const at = coreRule(
    'first_occurrence_from',
    givenRow(master),
    fromIso,
    given(rows),
    localTimeZone(),
  );
  return at && instant(at);
}

/** An event, as far as it is put on another day. */
interface Placeable {
  start: string;
  end: string;
  all_day: boolean;
  /** The zone it keeps its time of day in; this device's where none is given. */
  zone?: { tzid: string | null } | null;
}

const onClock = ({ start, end, all_day, zone }: Placeable) => ({
  start,
  end,
  all_day,
  tzid: zone?.tzid ?? null,
});

const canBeRead = (...instants: string[]) =>
  instants.every((at) => Number.isFinite(Date.parse(at)));

/** Times as the frontends write them. */
function times(at: { start: string; end: string }): { start: string; end: string } {
  return { start: instant(at.start), end: instant(at.end) };
}

/** `own` put on this device's day that `by` names, in its own kind. `null` where an
 *  instant cannot be read. */
export function onDayNamedBy(
  own: Placeable,
  by: { start: string; all_day: boolean },
): { start: string; end: string } | null {
  if (!canBeRead(own.start, own.end, by.start)) return null;
  const day = { at: by.start, all_day: by.all_day };
  return times(coreRule('on_day_named_by', onClock(own), day, localTimeZone()));
}

/** Where a copy that is cut at `cut` goes when "Diesen und alle folgenden" made the
 *  changed event all-day or gave it times of day. `null` where an instant cannot be
 *  read. */
export function kindChangedOnto(input: {
  cut: string;
  cutAllDay: boolean;
  before: { start: string; all_day: boolean };
  after: Placeable;
}): { start: string; end: string } | null {
  const { cut, cutAllDay, before, after } = input;
  if (!canBeRead(cut, before.start, after.start, after.end)) return null;
  return times(
    coreRule(
      'kind_changed_onto',
      { at: cut, all_day: cutAllDay },
      { at: before.start, all_day: before.all_day },
      onClock(after),
      localTimeZone(),
    ),
  );
}

/** An occurrence's instant, and whether it is a day of a series of days. */
export interface PairedAt {
  at: number;
  allDay: boolean;
}

/** Whether two occurrences stand for one appointment. */
export function pairs(a: PairedAt, b: PairedAt): boolean {
  if (!Number.isFinite(a.at) || !Number.isFinite(b.at)) return false;
  const placed = ({ at, allDay }: PairedAt) => ({
    at: new Date(at).toISOString(),
    all_day: allDay,
  });
  return coreRule('placed_alike', placed(a), placed(b), localTimeZone());
}

/**
 * The occurrence of this copy's series that stands for a changed occurrence of another
 * copy at `slotIso` ("Nur diesen Termin", K9 to K11): its slot, and the row the provider
 * keeps for it where it was changed before. `null` where the copy has none that near: it
 * gets nothing, and is named.
 */
export function pairedOccurrence<R extends RecurringEventLike>(
  master: SplittableEvent,
  slotIso: string,
  rows: readonly R[],
  slotAllDay: boolean,
): { slot: string; row: R | null } | null {
  if (!canBeRead(slotIso)) return null;
  const paired = coreRule(
    'paired_occurrence',
    givenRow(master),
    { at: slotIso, all_day: slotAllDay },
    given(rows),
    localTimeZone(),
  );
  return (
    paired && {
      slot: instant(paired.slot),
      row: paired.row === null ? null : rows[paired.row],
    }
  );
}

/**
 * The day a split cuts at, written out in `language`: the day the user sees
 * the occurrence on, for a sentence that has to name it after the dialog is
 * gone.
 */
export function cutoffDay(cutoffIso: string, language: string): string {
  const at = new Date(cutoffIso);
  return Number.isNaN(at.getTime())
    ? cutoffIso
    : formatLongDay(localDateKey(at), language);
}
