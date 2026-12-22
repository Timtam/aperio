// An appointment written anew: moved to another calendar, copied or
// duplicated.
//
// All three create a new appointment from one that stands, and a new one does
// not carry everything the old one had. So the row that will be written is made
// ready first, with what it loses, and the surface asks before anything is
// written ("Trotzdem verschieben?"). The write then sends exactly the row that
// was counted: read again after the yes, the series could be another one.
//
// Both frontends go through here with their own reads, so a drop on the
// desktop and a move on the phone lose, ask and refuse alike.

import { isProviderBusy } from './eventWriteError';
import type { ZoneSaveRefusal } from './generated/ZoneSaveRefusal';
import { intoCalendarRefusalOf, type RowIntoCalendar } from './intoCalendar';
import { cancellationNotice, type NoticeCalendar, type NoticeEvent } from './notifyAttendees';
import {
  type EndsByDateCalendar,
  endsByDateOf,
  isSeriesOccurrence,
  seriesIdOf,
  takesNoSeries,
} from './recurrence';
import {
  changedOccurrences,
  newSeriesRecurrence,
  planSeriesSplit,
  type SplittableEvent,
  type WholeSeries,
} from './seriesSplit';
import type { StepWriteOptions, StepWriteTarget } from './stepWrite';

export type WriteAnewMode = 'move' | 'copy' | 'duplicate';

/** An event as far as writing it anew asks. */
export type AnewEvent = SplittableEvent & NoticeEvent & RowIntoCalendar & { calendar_id: string };

/** The calendar an appointment comes from, by its row. */
export interface AnewSource extends EndsByDateCalendar, NoticeCalendar {
  account_id?: string;
  /** Its account moves an event between two of its calendars in one step. */
  moves_events?: boolean;
}

/** The calendar it is written into, by its row. */
export interface AnewTarget extends StepWriteTarget {
  account_id?: string;
}

/** What the new appointment does not have of the old one. */
export interface AnewLoss {
  /** The old one is marked cancelled. No calendar takes that with a new one,
   *  so it stands there as if it took place. */
  cancelled: boolean;
  /** The row written is a series (the sentence about `cancelled` says so). */
  series: boolean;
  /** How many occurrences changed on their own are back at their usual time,
   *  with the series' details. */
  changed: number;
  /** Its calendar cancels the old one for its guests, and nobody is invited
   *  to the new one. */
  guests: boolean;
}

export const NOTHING_LOST: AnewLoss = {
  cancelled: false,
  series: false,
  changed: 0,
  guests: false,
};

/** The row a move, a copy or a duplicate writes, and what is said before. */
export interface PreparedAnew<E> {
  /** The series as the new one it becomes, one occurrence as it stands, or
   *  the single appointment. */
  row: E;
  loss: AnewLoss;
  /** Why the target cannot take its zones (K2). Nothing is written then. */
  refusal?: ZoneSaveRefusal;
  /** It is a series, and the target takes none (decision 138): the phone's own
   *  calendars are the only such ones. Nothing is written then. */
  seriesRefused?: boolean;
}

/** The write that is made ready. */
export interface AnewWrite {
  mode: WriteAnewMode;
  /** 'occurrence' takes only that one out of its series. */
  scope?: 'occurrence' | 'series';
  source?: AnewSource | null;
  target?: AnewTarget | null;
}

/** What a surface hands to a write it prepared itself. */
export interface AnewOptions<E> extends StepWriteOptions {
  source?: AnewSource | null;
  target?: AnewTarget | null;
  /** The row as it was made ready for the question (`prepareAnew`). Absent, the
   *  write makes it ready itself. */
  prepared?: PreparedAnew<E>;
}

/** The reads of the frontend that writes. */
export interface AnewReads<E> {
  getEventById: (id: string, calendarId: string) => Promise<E | null>;
  /** The series with every changed occurrence, or an error: `live` asks the
   *  provider even where the cache is complete. */
  getWholeSeries: (event: E, live: boolean) => Promise<WholeSeries<E>>;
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

/**
 * Whether the account itself moves `event` from one of its calendars to
 * another, in one step that keeps everything: the host's own gate
 * (`host_core::event_write::move_by_provider`). It does so for a meeting whose
 * invitations go as a file, whose guests know it by its UID. `byFile` is that,
 * as the event is stored or as the save has it.
 */
export function movesWithProvider(
  byFile: boolean,
  from: AnewSource | null | undefined,
  to: AnewTarget | null | undefined,
): boolean {
  return (
    byFile &&
    from?.moves_events === true &&
    from.account_id != null &&
    from.account_id === to?.account_id
  );
}

/**
 * What writing `row` anew loses. `changed` are the series' occurrences changed
 * on their own (`changedOccurrences`), none for a single appointment. Read from
 * the row that is written: one occurrence taken out of a series is judged by
 * itself.
 */
export function anewLoss(
  row: AnewEvent,
  changed: readonly unknown[],
  mode: WriteAnewMode,
  source: NoticeCalendar | null | undefined,
): AnewLoss {
  const cancelled = row.cancelled === true;
  return {
    cancelled,
    series: Boolean(row.recurrence?.rrule),
    changed: changed.length,
    // Of a meeting that is cancelled already the guests know.
    guests: mode === 'move' && !cancelled && cancellationNotice(source, row) === 'always',
  };
}

/** The row that stands for the whole series `event` belongs to: `event` itself
 *  where it is that row, else the loaded master. */
async function seriesRowOf<E extends AnewEvent>(event: E, reads: AnewReads<E>): Promise<E> {
  const seriesId = seriesIdOf(event);
  if (event.id === seriesId) return event;
  const master = await reads.getEventById(seriesId, event.calendar_id);
  if (!master) throw new SeriesNotLoadedError(seriesId);
  return master;
}

/**
 * Make ready what a move, a copy or a duplicate of `event` writes.
 *
 * `scope` 'occurrence' takes one occurrence out of its series, as the single
 * appointment it becomes; it reads nothing. Otherwise the whole series goes,
 * from whichever of its rows the surface holds: its master with exactly its
 * real deletions as exceptions (`newSeriesRecurrence`, decisions 224, 259) and
 * its end settled on the calendar it comes from (140a).
 *
 * The series is read whole, a move's from the provider: its original is deleted
 * afterwards. A read that fails throws `SeriesNotLoadedError`, or the
 * provider's own refusal where it is busy, before anything is asked. What the
 * target refuses anyway is said without that read, and where the account moves
 * the event itself (`movesWithProvider`) the row goes as it is stored and
 * nothing is lost.
 */
export async function prepareAnew<E extends AnewEvent>(
  event: E,
  as: AnewWrite,
  reads: AnewReads<E>,
): Promise<PreparedAnew<E>> {
  const { mode, source, target } = as;
  if (as.scope === 'occurrence' && isSeriesOccurrence(event)) {
    return {
      row: event,
      // Out of its series: a single appointment, whatever its row carries.
      loss: { ...anewLoss(event, [], mode, source), series: false },
      refusal: intoCalendarRefusalOf(event, target, true),
    };
  }
  const stored = await seriesRowOf(event, reads);
  const refusal = intoCalendarRefusalOf(stored, target);
  const seriesRefused = Boolean(stored.recurrence?.rrule) && takesNoSeries(target);
  if (refusal || seriesRefused) return { row: stored, loss: NOTHING_LOST, refusal, seriesRefused };
  if (mode === 'move' && movesWithProvider(stored.invites_by_file === true, source, target)) {
    return { row: stored, loss: NOTHING_LOST };
  }
  if (!stored.recurrence?.rrule) return { row: stored, loss: anewLoss(stored, [], mode, source) };
  const { series, rows } = await readWhole(stored, mode === 'move', reads);
  return {
    row: { ...series, recurrence: newSeriesRecurrence(series, rows, endsByDateOf(source)) },
    loss: anewLoss(series, changedOccurrences(series, rows), mode, source),
    // As the provider has it now, its zones may be others.
    refusal: intoCalendarRefusalOf(series, target),
  };
}

/** The series read whole. A provider that is busy says so itself; any other
 *  failure is a series that could not be loaded. */
export async function readWhole<E extends { id: string }>(
  series: E,
  live: boolean,
  reads: Pick<AnewReads<E>, 'getWholeSeries'>,
): Promise<WholeSeries<E>> {
  try {
    return await reads.getWholeSeries(series, live);
  } catch (err) {
    if (isProviderBusy(err)) throw err;
    throw new SeriesNotLoadedError(series.id);
  }
}

/** How long a series is read before the surface says it is still reading. */
const SLOW_READ_MS = 1000;

/**
 * Run `read`, and `say` that it is still going where it takes longer than a
 * moment: a drop or a key press shows nothing while the provider is asked, and
 * silence reads as "nothing happened".
 */
export async function sayingWhenSlow<T>(read: () => Promise<T>, say: () => void): Promise<T> {
  const timer = setTimeout(say, SLOW_READ_MS);
  try {
    return await read();
  } finally {
    clearTimeout(timer);
  }
}

/** What a save in an editor loses that puts the appointment into another
 *  calendar, and the series it read to know. */
export interface SavedMove<E> {
  loss: AnewLoss;
  /** The whole series as the provider has it, for the save to write from; none
   *  where no whole series goes, or none is read. */
  whole: WholeSeries<E> | null;
}

/**
 * Read what a save in an editor loses by putting `event` into another calendar:
 * it is written anew there, as a move writes it, with the edit. `event` is the
 * row the editor opened.
 *
 * `scope` as for `prepareAnew`; `cutIso` is the occurrence "this and all
 * following" starts from. Only where nothing comes before it does the whole
 * series go; a series cut in two creates its second half as it does in its own
 * calendar, and nothing is asked here. `byFile` is whether the invitations go
 * as a file, as stored or as the save has it, and `invitesAnew` whether this
 * save invites the guests to the new appointment.
 */
export async function prepareSavedMove<E extends AnewEvent>(
  event: E,
  as: {
    scope: 'occurrence' | 'series';
    cutIso?: string | null;
    byFile: boolean;
    invitesAnew: boolean;
    source: AnewSource | null | undefined;
    target: AnewTarget | null | undefined;
  },
  reads: AnewReads<E>,
): Promise<SavedMove<E>> {
  const { source, target } = as;
  const lossOf = (row: E, rows: readonly E[], single = false): AnewLoss => {
    const loss = anewLoss(row, changedOccurrences(row, rows), 'move', source);
    return { ...loss, series: loss.series && !single, guests: loss.guests && !as.invitesAnew };
  };
  if (as.scope === 'occurrence') return { loss: lossOf(event, [], true), whole: null };
  const stored = await seriesRowOf(event, reads);
  if (movesWithProvider(as.byFile || stored.invites_by_file === true, source, target)) {
    return { loss: NOTHING_LOST, whole: null };
  }
  if (!stored.recurrence?.rrule) return { loss: lossOf(stored, []), whole: null };
  const whole = await readWhole(stored, true, reads);
  if (as.cutIso != null) {
    const plan = planSeriesSplit(whole.series, as.cutIso, whole.rows);
    if (plan?.kind !== 'whole') return { loss: NOTHING_LOST, whole: null };
  }
  return { loss: lossOf(whole.series, whole.rows), whole };
}

/**
 * The row an editor holds, with the deleted occurrences of the series as it was
 * just read: its rows are judged against them, and one deleted elsewhere since
 * would come back. Everything else stays what the editor shows.
 */
export function withReadExceptions<E extends AnewEvent>(row: E, move: SavedMove<E> | null): E {
  const read = move?.whole?.series.recurrence;
  if (!read || !row.recurrence) return row;
  return { ...row, recurrence: { ...row.recurrence, exceptions: read.exceptions } };
}
