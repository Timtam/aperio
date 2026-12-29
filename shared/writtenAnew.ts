// What a series cut in two does with the occurrences after the cut that were changed on their
// own, for a group's copies; an editor's own save is the host's (`host_core::event_edit`).
// And how a surface waits while a series is read.

import { isProviderBusy } from './eventWriteError';
import type { RecurrenceCapabilities } from './generated/RecurrenceCapabilities';
import {
  type CalendarIntoWhich,
  intoCalendarRefusalOf,
  type RowIntoCalendar,
  zonesWrittenInto,
} from './intoCalendar';
import { dayNamedBy, overrideIdFor, overrideRecurrenceIso, slotWrittenAnew } from './recurrence';
import {
  changedOccurrences,
  seriesFromCut,
  type SeriesSplitPlan,
  type SplittableEvent,
  type WholeSeries,
} from './seriesSplit';

/** A calendar, by its row, as far as the changed occurrences of a series go into it. */
export type OccurrenceTarget =
  | (NonNullable<CalendarIntoWhich> & {
      recurrence_capabilities?: Partial<
        Pick<RecurrenceCapabilities, 'deletions_in_steps' | 'takes_changed_occurrences'>
      > | null;
    })
  | null
  | undefined;

/** The reads of the frontend that writes. */
export interface AnewReads<E> {
  getEventById: (id: string, calendarId: string) => Promise<E | null>;
  /** The series with every changed occurrence, or an error: `live` asks the
   *  provider even where the cache is complete, and with `movesTo`, the
   *  calendar a move goes to, what Aperio last read will do where the provider
   *  cannot be asked and the move can wait (`WholeSeries.kept`). */
  getWholeSeries: (event: E, live: boolean, movesTo?: string) => Promise<WholeSeries<E>>;
}

/** The series a row belongs to could not be loaded, so nothing was written: an
 *  occurrence's own fields cannot stand in for the series, nor rows that may
 *  miss a changed occurrence. The surface names the event in the user's
 *  language. */
export class SeriesNotLoadedError extends Error {
  readonly seriesId: string;

  constructor(seriesId: string) {
    super(`the series ${seriesId} could not be loaded; nothing was changed`);
    this.name = 'SeriesNotLoadedError';
    this.seriesId = seriesId;
  }
}

/** The changed occurrences of a series, by whether they go along with it. */
interface CarriedOccurrences<E> {
  /** As the new series brings them. */
  changed: E[];
  /** The rows that stay behind, as they were read. */
  left: E[];
}

/**
 * The changed occurrences that `series` brings into `target`, a calendar that
 * takes them with a new series (`takes_changed_occurrences`): each under the
 * occurrence it stands in for, on the zones it stood on. `series` carries the
 * rule it is written with; one behind the end of that rule goes along too, as
 * the calendars that keep such rows show them. One whose occurrence cannot be
 * read stays behind and is counted with what is lost, and so is
 * one whose zones the target cannot store, where it stores an occurrence's own
 * (`occurrence_zone`). Where it does not (Exchange), every occurrence stands
 * in its series' zones there, at the same moment.
 *
 * A target that writes them one by one (`deletions_in_steps`) changes the
 * occurrences its own rule makes: one it makes none for stays behind, and one
 * that is over before today, as the past deletions do (263): a series years
 * old would not fit the time such a write has.
 */
function carriedOccurrences<E extends SplittableEvent & RowIntoCalendar & { end: string }>(
  series: E,
  rows: readonly E[],
  target: OccurrenceTarget,
): CarriedOccurrences<E> {
  const carried: CarriedOccurrences<E> = { changed: [], left: [] };
  const { takes_changed_occurrences: takes, deletions_in_steps: inSteps } =
    target?.recurrence_capabilities ?? {};
  const today = new Date().setHours(0, 0, 0, 0);
  const { within, outside } = changedOccurrences(series, rows);
  const zonesOf = (row: E) =>
    !intoCalendarRefusalOf(row, target, true)
      ? zonesWrittenInto(row, target, true)
      : target?.occurrence_zone !== true && { tzid: series.tzid, end_tzid: series.end_tzid };
  const goes = (row: E, at: number) =>
    takes === true &&
    Number.isFinite(at) &&
    !(inSteps && (outside.includes(row) || (at < today && Date.parse(row.end) <= today)));
  for (const row of [...within, ...outside]) {
    const at = slotWrittenAnew(series, Date.parse(overrideRecurrenceIso(row) ?? ''));
    const zones = zonesOf(row);
    if (!zones || !goes(row, at)) {
      carried.left.push(row);
      continue;
    }
    carried.changed.push({
      ...row,
      ...zones,
      id: overrideIdFor(series.id, new Date(at).toISOString()),
      recurrence: null,
    });
  }
  return carried;
}

/**
 * What a cut from one occurrence on ("this and all following") does with the occurrences
 * after it that were changed on their own (Toni, 2026-12-25): they go along with the new part
 * where `target` takes them, or are counted as `lost`. The cut's own occurrence, changed on
 * its own, always counts: the new part begins with what the save makes of the series there.
 *
 * `stands`: the save leaves the occurrences at their place. A changed one stands in for an
 * occurrence, so where every one of them moves none goes along.
 */
export function occurrencesAfterCut<
  E extends SplittableEvent & RowIntoCalendar & { end: string },
>(input: {
  master: E;
  plan: SeriesSplitPlan;
  cutoffIso: string;
  rows: readonly E[];
  stands: boolean;
  target: OccurrenceTarget;
}): { changed: E[]; lost: number } {
  const { master, plan, cutoffIso, rows, stands, target } = input;
  const series = seriesFromCut(master, plan, cutoffIso);
  const { rrule } = plan.tail;
  // An all-day slot may be spelled hours off its day (decision 95).
  const near = master.all_day ? 12 * 60 * 60 * 1000 : 0;
  const fromCut = (row: E) =>
    Date.parse(overrideRecurrenceIso(row) ?? '') - Date.parse(cutoffIso);
  const atCut = rows.filter((row) => !row.cancelled && Math.abs(fromCut(row)) <= near).length;
  if (!rrule) return { changed: [], lost: atCut };
  const part = { ...series, recurrence: { ...series.recurrence, rrule, exceptions: [] } };
  const after = rows.filter((row) => !(fromCut(row) <= near));
  const { changed, left } = stands
    ? carriedOccurrences(part, after, target)
    : { changed: [], left: after };
  const { within, outside } = changedOccurrences(part, left);
  // One the new rule makes no occurrence for would stand beside the new part.
  const beside = new Set(changedOccurrences(part, changed).outside);
  return {
    changed: changed.filter((row) => !beside.has(row)),
    lost: atCut + within.length + outside.length + beside.size,
  };
}

/** The changed occurrences a create sends with its series: absent where there
 *  are none, as the host reads a create without them. */
export function changedOccurrencesOf<E>(changed: readonly E[]): { changed_occurrences?: E[] } {
  return changed.length > 0 ? { changed_occurrences: [...changed] } : {};
}

/** The series read whole, to be moved to the calendar `movesTo` where one is
 *  named. A provider that is busy says so itself; any other failure is a series
 *  that could not be loaded. */
export async function readWhole<E extends { id: string }>(
  series: E,
  live: boolean,
  reads: Pick<AnewReads<E>, 'getWholeSeries'>,
  movesTo?: string,
): Promise<WholeSeries<E>> {
  try {
    return await reads.getWholeSeries(series, live, movesTo);
  } catch (err) {
    if (isProviderBusy(err)) throw err;
    throw new SeriesNotLoadedError(series.id);
  }
}

/**
 * How a surface waits while a series is read before its question: its "please
 * wait" dialog is up while `read` runs, and gone before this settles.
 */
export type ReadWait = <T>(read: () => Promise<T>) => Promise<T>;

/** How long a read runs before a surface shows that it waits: short enough
 *  that nothing else is opened meanwhile, which the question or the wait of
 *  the write would land on, long enough that a read from the cache shows
 *  nothing. */
export const SLOW_READ_MS = 300;

/**
 * Run `read`, with the surface's wait around it where it takes longer than
 * `after`: a drop or a key press shows nothing while the provider is asked, and
 * silence reads as "nothing happened". `show` answers whether it opened one;
 * `hide` settles once it is gone. `failed` is for a surface that has nowhere
 * else to say it: the wait on screen turns into the reason, and what it
 * answers is thrown on; without it the wait is hidden as after any read.
 */
export async function waitingWhenSlow<T>(
  read: () => Promise<T>,
  wait: {
    show: () => boolean;
    hide: () => Promise<void>;
    failed?: (err: unknown) => unknown;
  },
  after: number = SLOW_READ_MS,
): Promise<T> {
  let shown = false;
  const timer = setTimeout(() => {
    shown = wait.show();
  }, after);
  try {
    return await read();
  } catch (err) {
    if (!shown || !wait.failed) throw err;
    shown = false;
    throw wait.failed(err);
  } finally {
    clearTimeout(timer);
    if (shown) await wait.hide();
  }
}

/** Where an appointment stands: its two edges and the zones they name. */
export interface StandingTimes {
  start: string;
  end: string;
  all_day: boolean;
  tzid?: string | null;
  end_tzid?: string | null;
}

/** Whether a save leaves an appointment where it was opened. An all-day edge
 *  is the day it names, whichever instant of the night spells it. */
export function timesStand(opened: StandingTimes, saved: StandingTimes): boolean {
  const at = (iso: string) => {
    const instant = Date.parse(iso);
    return opened.all_day && saved.all_day ? dayNamedBy(instant) : instant;
  };
  return (
    at(opened.start) === at(saved.start) &&
    at(opened.end) === at(saved.end) &&
    opened.all_day === saved.all_day &&
    (opened.tzid ?? null) === (saved.tzid ?? null) &&
    (opened.end_tzid ?? null) === (saved.end_tzid ?? null)
  );
}
