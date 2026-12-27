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
import type { RecurrenceCapabilities } from './generated/RecurrenceCapabilities';
import {
  type CalendarIntoWhich,
  intoCalendarRefusalOf,
  type RowIntoCalendar,
  zonesWrittenInto,
} from './intoCalendar';
import { cancellationNotice, type NoticeCalendar, type NoticeEvent } from './notifyAttendees';
import {
  dayNamedBy,
  type EndsByDateCalendar,
  endsByDateOf,
  isSeriesOccurrence,
  overrideIdFor,
  overrideRecurrenceIso,
  ruleFromCut,
  seriesIdOf,
  slotWrittenAnew,
  takesNoSeries,
} from './recurrence';
import {
  changedOccurrences,
  newSeriesRecurrence,
  planSeriesSplit,
  seriesFromCut,
  type KeptSeries,
  type SeriesSplitPlan,
  type SplittableEvent,
  type WholeSeries,
} from './seriesSplit';
import {
  createsInSteps,
  type StepWriteOptions,
  type StepWriteRecurrence,
  type StepWriteTarget,
} from './stepWrite';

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
  id?: string;
  account_id?: string;
}

/** A calendar, by its row, as far as the changed occurrences of a series go into it. */
export type OccurrenceTarget =
  | (NonNullable<CalendarIntoWhich> & {
      recurrence_capabilities?: Partial<
        Pick<RecurrenceCapabilities, 'deletions_in_steps' | 'takes_changed_occurrences'>
      > | null;
    })
  | null
  | undefined;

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
  /** How many of them lie where the new series has no occurrence, and are
   *  gone. */
  outside: number;
  /** Its calendar cancels the old one for its guests, and nobody is invited
   *  to the new one. */
  guests: boolean;
}

export const NOTHING_LOST: AnewLoss = {
  cancelled: false,
  series: false,
  changed: 0,
  outside: 0,
  guests: false,
};

/** The row a move, a copy or a duplicate writes, and what is said before. */
export interface PreparedAnew<E> {
  /** The series as the new one it becomes, one occurrence as it stands, or
   *  the single appointment. */
  row: E;
  /** The occurrences of that series changed on their own, as the target takes
   *  them with it (`carriedOccurrences`). */
  changed: E[];
  loss: AnewLoss;
  /** The series as Aperio last read it, where its provider cannot be asked
   *  (`WholeSeries.kept`). The write brings it along, for the series is read
   *  again before it goes out. */
  kept?: KeptSeries<E>;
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
 * Whether moving `row` into `to` creates its series there in steps
 * (`createsInSteps`): never where the account moves it itself.
 */
export function movesInSteps(
  row: { invites_by_file?: boolean; recurrence?: StepWriteRecurrence | null },
  from: AnewSource | null | undefined,
  to: AnewTarget | null | undefined,
  changed?: readonly unknown[],
): boolean {
  return (
    !movesWithProvider(row.invites_by_file === true, from, to) &&
    createsInSteps(to, row.recurrence, changed)
  );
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
 * read stays behind and is counted with what is lost (`anewLoss`), and so is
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
 * What a cut from one occurrence on ("this and all following") does with the
 * occurrences after it that were changed on their own (Toni, 2026-12-25): they
 * go along with the new part where `target` takes them, or are counted as lost
 * there. The cut's own occurrence, changed on its own, always counts: the new
 * part begins with what the save makes of the series there.
 *
 * `stands`: the save leaves the occurrences at their place. A changed one
 * stands in for an occurrence, so where every one of them moves none goes
 * along; they are counted by the rule they stand on now. `rrule` is the rule
 * of the new part where the save sets another one, `null` where it repeats no
 * more: no series is missing a changed occurrence then.
 */
export function occurrencesAfterCut<
  E extends SplittableEvent & RowIntoCalendar & { end: string },
>(input: {
  master: E;
  plan: SeriesSplitPlan;
  cutoffIso: string;
  rows: readonly E[];
  stands: boolean;
  rrule?: string | null;
  target: OccurrenceTarget;
}): { changed: E[]; loss: AnewLoss } {
  const { master, plan, cutoffIso, rows, stands, target } = input;
  const series = seriesFromCut(master, plan, cutoffIso);
  const isSet = input.rrule === null || (stands && input.rrule !== undefined);
  const rrule = isSet ? input.rrule : plan.tail.rrule;
  // An all-day slot may be spelled hours off its day (decision 95).
  const near = master.all_day ? 12 * 60 * 60 * 1000 : 0;
  const fromCut = (row: E) =>
    Date.parse(overrideRecurrenceIso(row) ?? '') - Date.parse(cutoffIso);
  const atCut = rows.filter((row) => !row.cancelled && Math.abs(fromCut(row)) <= near).length;
  if (!rrule) return { changed: [], loss: { ...NOTHING_LOST, changed: atCut } };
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
    loss: {
      ...NOTHING_LOST,
      series: true,
      changed: within.length + atCut,
      outside: outside.length + beside.size,
    },
  };
}

/** The changed occurrences a create sends with its series: absent where there
 *  are none, as the host reads a create without them. */
export function changedOccurrencesOf<E>(changed: readonly E[]): { changed_occurrences?: E[] } {
  return changed.length > 0 ? { changed_occurrences: [...changed] } : {};
}

/**
 * What writing `row` anew loses. `rows` are the series' other rows, none for a
 * single appointment, and `left` those of them that do not go along
 * (`carriedOccurrences`). Read from the row that is written: one occurrence
 * taken out of a series is judged by itself.
 */
export function anewLoss(
  row: AnewEvent,
  rows: readonly AnewEvent[],
  mode: WriteAnewMode,
  source: NoticeCalendar | null | undefined,
  left: readonly AnewEvent[] = rows,
): AnewLoss {
  const cancelled = row.cancelled === true;
  const { within, outside } = changedOccurrences(row, left);
  // A guest may be invited to one changed occurrence alone. Of a meeting that
  // is cancelled already the guests know.
  const told = [row, ...rows.filter((other) => !other.cancelled)];
  return {
    cancelled,
    series: Boolean(row.recurrence?.rrule),
    changed: within.length,
    outside: outside.length,
    guests:
      mode === 'move' &&
      !cancelled &&
      told.some((meeting) => cancellationNotice(source, meeting) === 'always'),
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
 * its end settled on the calendar it comes from (140a), and with its changed
 * occurrences where the target takes them (`carriedOccurrences`).
 *
 * The series is read whole, a move's from the provider: its original is deleted
 * afterwards. Where the provider cannot be asked and the move can wait, it is
 * written from what Aperio last read (`kept`), and read before it goes out. A
 * read that fails throws `SeriesNotLoadedError`, or the provider's own refusal
 * where it is busy, before anything is asked. What the target refuses anyway is
 * said without that read, and where the account moves the event itself
 * (`movesWithProvider`) the row goes as it is stored and nothing is lost.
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
      changed: [],
      // Out of its series: a single appointment, whatever its row carries.
      loss: anewLoss({ ...event, recurrence: null }, [], mode, source),
      refusal: intoCalendarRefusalOf(event, target, true),
    };
  }
  const stored = await seriesRowOf(event, reads);
  const refusal = intoCalendarRefusalOf(stored, target);
  const seriesRefused = Boolean(stored.recurrence?.rrule) && takesNoSeries(target);
  const asStored = { row: stored, changed: [] };
  if (refusal || seriesRefused) return { ...asStored, loss: NOTHING_LOST, refusal, seriesRefused };
  if (mode === 'move' && movesWithProvider(stored.invites_by_file === true, source, target)) {
    return { ...asStored, loss: NOTHING_LOST };
  }
  if (!stored.recurrence?.rrule) return { ...asStored, loss: anewLoss(stored, [], mode, source) };
  const isMove = mode === 'move';
  const whole = await readWhole(stored, isMove, reads, isMove ? target?.id : undefined);
  const { series, rows } = whole;
  const { changed, left } = carriedOccurrences(series, rows, target);
  return {
    row: { ...series, recurrence: newSeriesRecurrence(series, rows, endsByDateOf(source)) },
    changed,
    loss: anewLoss(series, rows, mode, source, left),
    // As the provider has it now, its zones may be others.
    refusal: intoCalendarRefusalOf(series, target),
    ...(whole.kept ? { kept: whole.kept } : {}),
  };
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

/** A save in an editor that puts the appointment into another calendar, as its
 *  form has it. */
export interface SavedMoveForm {
  /** What the save changes where one occurrence of a series is open, `null`
   *  where a series or a single appointment is. */
  scope: 'series' | 'occurrence' | 'this_and_future' | null;
  /** The slot of the open occurrence. */
  occurrenceIso: string | null;
  /** The rule the form holds; none where the repeat is switched off. */
  rrule: string | null;
  /** The start the user set that rule at, `null` where it is the series' own
   *  (`ruleSetAtIn`). */
  ruleSetAt: string | null;
  /** An answer moved the series onto another clock, its rule with it. */
  zoneAnswered: boolean;
  /** The save leaves the start, the end and their zones as they were opened
   *  (`timesStand`): the series' occurrences stay where they are. */
  timesStand: boolean;
  /** The save puts the appointment into another calendar. */
  elsewhere: boolean;
  /** The invitations go as a file, as stored or as the save has it. */
  byFile: boolean;
  /** The save lets the provider invite, where it creates an appointment. */
  sendInvitations: boolean;
  source: AnewSource | null | undefined;
  target: (AnewTarget & { id: string }) | null | undefined;
}

/** What a yes to the question answers: the form's facts it was asked about. */
export function savedMoveKey(form: SavedMoveForm): string {
  const { scope, occurrenceIso, rrule, ruleSetAt, zoneAnswered, timesStand: stand } = form;
  const { byFile, sendInvitations, target } = form;
  return JSON.stringify([
    scope,
    occurrenceIso,
    rrule,
    ruleSetAt,
    zoneAnswered,
    stand,
    byFile,
    sendInvitations,
    target?.id,
  ]);
}

/** What a save in an editor loses that puts the appointment into another
 *  calendar or cuts its series, and the series it read to know. */
export interface SavedMove<E> {
  /** The form it was read for (`savedMoveKey`): the fields can change while a
   *  series is read, and the yes answers no other save. */
  key: string;
  /** The save cuts the series, and what is lost is lost to its new part. */
  split: boolean;
  loss: AnewLoss;
  /** The changed occurrences the new series brings, for the save to send with
   *  it. None where the save moves its occurrences: a changed one stands in
   *  for an occurrence at its old place. */
  changed: E[];
  /** The whole series, for the save to write from: as the provider has it where
   *  it goes into another calendar. None where none is read. */
  whole: WholeSeries<E> | null;
}

/**
 * Read what a save in an editor loses by putting `event` into another calendar:
 * it is written anew there, as a move writes it, with the edit. `event` is the
 * row the editor opened.
 *
 * "This and all following" takes the whole series only where nothing comes
 * before the open occurrence. Else the series is cut in two, in its own calendar
 * too, and what counts is what its new part loses (`occurrencesAfterCut`). The
 * series is read from its provider for that as well: the save is held against
 * the series, not against its changed occurrences. What is lost is read from the rule the save writes: with the repeat switched off no series is
 * missing a changed occurrence. A rule set at another start, or on another
 * clock, does not fit the series as it is stored: the save moves the whole
 * series there, every occurrence with it, so they are counted by the rule they
 * stand on now.
 *
 * Where the save leaves the series' times alone, the provider still has them
 * and the target takes them, the changed occurrences go along as they are. One behind an end the save sets is
 * cut off with it, as it is in the series' own calendar.
 */
export async function prepareSavedMove<E extends AnewEvent>(
  event: E,
  form: SavedMoveForm,
  reads: AnewReads<E>,
): Promise<SavedMove<E>> {
  const { source, target } = form;
  const key = savedMoveKey(form);
  const single = form.scope === 'occurrence';
  // A series, and an appointment that stays one, moves silently; only an
  // occurrence carved out is created with the invitations the form offers.
  const invitesAnew = form.byFile || (single && form.sendInvitations);
  const lossOf = (
    stored: E,
    rows: readonly E[],
    stands = form.timesStand,
  ): Pick<SavedMove<E>, 'loss' | 'changed'> => {
    const { recurrence } = stored;
    const moved =
      form.zoneAnswered ||
      (form.ruleSetAt !== null && Date.parse(form.ruleSetAt) !== Date.parse(stored.start));
    const set = single ? null : form.rrule?.trim();
    const rrule = set && moved ? recurrence?.rrule : set;
    const row = { ...stored, recurrence: recurrence && rrule ? { ...recurrence, rrule } : null };
    const ended = rrule !== recurrence?.rrule ? changedOccurrences(row, rows).outside : [];
    const standing = rows.filter((other) => !ended.includes(other));
    const { changed, left } =
      stands && !moved
        ? carriedOccurrences(row, standing, target)
        : { changed: [], left: standing };
    const loss = anewLoss(row, rows, 'move', source, [...left, ...ended]);
    return { changed, loss: { ...loss, guests: loss.guests && !invitesAnew } };
  };
  const none = { key, split: false, whole: null };
  const nothing = { ...none, loss: NOTHING_LOST, changed: [] };
  if (single) return { ...none, ...lossOf(event, []) };
  // Under the id the editor knows it by, as its rows are read by that: it may have another
  // one since.
  const stored = { ...(await seriesRowOf(event, reads)), id: seriesIdOf(event) };
  const cutAt = form.scope === 'this_and_future' ? form.occurrenceIso : null;
  const goesItself = movesWithProvider(
    form.byFile || stored.invites_by_file === true,
    source,
    target,
  );
  if (cutAt == null && goesItself) return nothing;
  if (!stored.recurrence?.rrule) {
    return form.elsewhere ? { ...none, ...lossOf(stored, []) } : nothing;
  }
  let whole = await readWhole(stored, true, reads, target?.id);
  if (cutAt != null) {
    const plan = planSeriesSplit(whole.series, cutAt, whole.rows);
    if (plan?.kind === 'cut') {
      const loss = lossAfterCut(event, stored, whole, plan, cutAt, form);
      return { key, split: true, ...loss, whole };
    }
    if (plan === null || goesItself || !form.elsewhere) return nothing;
    // Such a save does not wait: nothing but the provider's answer will do.
    if (whole.kept) whole = await readWhole(stored, true, reads);
  }
  // The rows name places of the series as the provider has it. The save writes
  // the times the editor holds, or a cut of the series at them: they fit only
  // where nobody moved the series since.
  const stands = form.timesStand && timesStand(stored, whole.series);
  return { key, split: false, ...lossOf(whole.series, whole.rows, stands), whole };
}

/** What the new part of a series loses that the save cuts at `cutAt`, where
 *  `event` was opened. The series was `stored` when it was. */
function lossAfterCut<E extends AnewEvent>(
  event: E,
  stored: E,
  { series, rows }: WholeSeries<E>,
  plan: SeriesSplitPlan,
  cutAt: string,
  form: SavedMoveForm,
): Pick<SavedMove<E>, 'loss' | 'changed'> {
  const at = Date.parse(cutAt);
  const set = form.rrule?.trim();
  const isSetHere = form.ruleSetAt === null || Date.parse(form.ruleSetAt) === at;
  const stands = form.timesStand && !form.zoneAnswered && timesStand(stored, series);
  return occurrencesAfterCut({
    master: series,
    plan,
    cutoffIso: cutAt,
    rows,
    // Opened at another time than its series has, the whole new part takes that. Where
    // the series itself is open, the form was read against it (`timesStand`).
    stands: stands && isSetHere && (event.id === stored.id || Date.parse(event.start) === at),
    rrule:
      set === series.recurrence?.rrule ? undefined
      : set ? ruleFromCut(set, plan.occurrencesBefore)
      : null,
    target: form.target,
  });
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
