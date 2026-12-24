// Splitting a series at one of its occurrences — "this and all following".
//
// The move itself is two writes that must both happen or neither: a NEW series
// takes over from the chosen occurrence carrying the change, and the original
// series is truncated to end just before it. Between those two writes the
// appointment shows twice from the cutoff, and every detail of the arithmetic
// decides whether the two halves line up afterwards:
//
//   - RFC-5545 COUNT counts every slot the RULE generates, INCLUDING the ones
//     an EXDATE suppresses. Counting the visible occurrences before the cutoff
//     therefore undercounts, and the tail is created one occurrence too long —
//     a phantom appointment past the end of the series.
//   - EXDATEs at or after the cutoff belong to the TAIL. Left behind on the
//     truncated head they do nothing, and the tail resurrects an occurrence the
//     user had explicitly deleted (or doubles one they had moved, its
//     suppressing EXDATE gone).
//   - The tail is a CONTINUATION, so it keeps the master's zone verbatim,
//     floating zones included. Stamping only the tail makes the two halves
//     expand an hour apart across a DST boundary. A zone chosen for the tail
//     (K8) moves it as a series of its own first (`answeredTail`): its rule,
//     its bound and its deletions are then reckoned on that clock.
//   - Attendees have to hear about the truncation as well as the new tail. On
//     notify-flag providers a silent truncate leaves them holding the old
//     occurrences AND an invitation to the new ones.
//   - The tail is created FIRST and the head cut after (decision 136). The
//     other order lost data: a cut that landed and a tail that did not left
//     the series ending at the cutoff, and putting the head back restored only
//     its rule — the changed and deleted occurrences the cut had dropped at the
//     provider stayed dropped. Deleting a series just created is an exact undo.
//   - But only when the cut certainly never reached the provider (decision
//     144). After a network failure it may have landed, and deleting the tail
//     then would leave the series ending at the cutoff after all. So both stay,
//     and the user is told the series may show twice from the cutoff. The new
//     series is there, so the split counts as written (decision 145): it gets
//     what a written tail gets, and nothing offers to write it again.
//
// That reasoning lived inline in both editors, and carrying an edit to a
// group's other copies would have made it four. It lives here now: the
// arithmetic in `planSeriesSplit`, the order and the undo in
// `writeSeriesSplit`. What each caller still owns is the SHAPE of the row it
// creates — a copy keeps its own colour, reminders and calendar, and only the
// caller knows those.
//
// And one case is no split at all (decision 118). When nothing the calendar
// shows lies before the cutoff — the user picked the first occurrence, or every
// earlier one was deleted — there is no head to keep. Cutting it anyway wrote a
// rule that ends before it starts: the views showed nothing, but the reminder
// expansion rejects such a rule and falls back to the series start, so the
// deleted series went on ringing, on every device. "This and all following" is
// then the whole series, and the plan says so (`kind: 'whole'`): a delete
// deletes it, an edit rewrites it in place, keeping its id.
//
// What the calendar shows is the master AND the occurrences the provider keeps
// as rows of their own (decision 125). A master's exceptions alone cannot say
// it: Exchange lists the slot of every occurrence changed in Outlook among
// them, next to the deleted ones, and Google keeps a deleted occurrence as a
// cancelled row instead. So the plan reads the series' rows too
// (`readSeriesRows`), and every caller has to hand them over.
//
// The same rows decide what the NEW series must not show (decision 134): the
// occurrences the calendar shows nothing for (`deletedSlots`). Taken from the
// master's exceptions alone, a split brought back every occurrence Google
// keeps deleted as a cancelled row, and it deleted from both halves every
// occurrence Exchange lists among its exceptions because it was CHANGED.
//
// Those rows are read by the series' id, not by a stretch of dates (decision
// 135): a row counts by the slot it names, its own times can lie anywhere,
// and the series can run for years. The host answers with every row its cache
// holds for the series, cancelled ones included, and with how far that cache
// reaches (decision 139) — Exchange and CalDAV hand over the whole calendar,
// Google only a window around today.

import { localDateKey } from './dateKey';
import { droppedOnDay } from './dayDrag';
import { eventWriteLeftover, neverSent, writeNeverLanded } from './eventWriteError';
import { formatLongDay } from './intlNames';
import type { SeriesReach } from './generated/SeriesReach';
import type { RecurringEventLike } from './recurrence';
import {
  carriedEnd,
  endFacts,
  expandAll,
  expandEvent,
  isExpandedOccurrence,
  movedSeriesUntil,
  moveSeriesInstant,
  nthOccurrence,
  occurrenceCount,
  overrideIdFor,
  overrideRecurrenceIso,
  overrideSeriesId,
  deviceZoneName,
  ruleFromCut,
  seriesDayKey,
  seriesHasOccurrence,
  seriesZoneOf,
  slotMatcher,
  splitRRuleForEdit,
} from './recurrence';
import { deviceDefaultZone, deviceZoneFacts } from './eventZoneForm';
import type { EventZoneCalendar } from './generated/EventZoneCalendar';
import type { PickedZone } from './generated/PickedZone';
import { movedSlots, type SlotMove } from './seriesClock';
import {
  seriesAsAnswered,
  zoneMoveOf,
  type SeriesLike,
  type ZoneAnswer,
  type ZoneMove,
} from './seriesZoneForm';
import { shiftSeriesRule, type SeriesShift, type ShiftRefusal } from './seriesShift';
import { tailExceptions } from './tailExceptions';
import type { TailSlot } from './types';

/** The least a master needs for its series to be split. */
export interface SplittableEvent extends RecurringEventLike {
  all_day: boolean;
}

/** The recurrence the tail series is created with, as a plan reckons it:
 *  the rule, the exceptions, and the zone it repeats on. */
export interface TailRecurrence {
  rrule: string;
  exceptions: string[];
  tzid: string | null;
}

/** The repeat and the zones the series from the cutoff on is written with:
 *  the zone on the event, as the zone of its start and of its end
 *  (DESIGN-event-time-zone.md, T1), never in the repeat. */
export interface TailSeries {
  recurrence: { rrule: string; exceptions: string[] } | null;
  tzid: string | null;
  end_tzid: string | null;
}

/** What cutting this series at this occurrence would do. */
export type SeriesSplitPlan = SeriesCutPlan | WholeSeriesPlan;

interface SeriesPlanCommon {
  /**
   * The recurrence from the cutoff on: the NEW tail series' after a cut, the
   * series' own after a whole-series rewrite.
   */
  tail: TailRecurrence;
  /**
   * How many occurrences the RULE generates before the cutoff.
   *
   * Exposed because it is the number the COUNT arithmetic turns on, and a test
   * that cannot see it can only check the split from the outside.
   */
  occurrencesBefore: number;
  /**
   * The occurrences from the cutoff on that the calendar shows nothing for
   * (`deletedSlots`): what the series written from the cutoff must not show
   * either, wherever an edit moves them (`tailSeriesFor`).
   */
  deleted: string[];
  /**
   * The exceptions from the cutoff on that a row of the series stands in for:
   * Exchange lists the slot of an occurrence changed in Outlook among them.
   * Only a series rewritten in place keeps them, as they are spelled; a new
   * series owns no rows.
   */
  standing: string[];
}

/** The series keeps a head: at least one occurrence before the cutoff. */
export interface SeriesCutPlan extends SeriesPlanCommon {
  kind: 'cut';
  /** The rule the ORIGINAL series keeps: everything strictly before the cutoff. */
  headRule: string;
}

/**
 * Nothing the calendar shows lies before the cutoff, so "this and all
 * following" is the whole series. There is no head rule on purpose: every
 * caller has to decide what the whole series means for it, and the compiler
 * says so wherever one does not.
 */
export interface WholeSeriesPlan extends SeriesPlanCommon {
  kind: 'whole';
}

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

/**
 * The slots of this series the calendar shows nothing for, from its master and
 * its rows (`readSeriesRows`): the occurrences a series that continues it must
 * not show either.
 *
 * - A master's exception with no live row of the series in its slot: the
 *   provider deleted that occurrence. An exception WITH a live row is no
 *   deletion: Exchange lists the slot of every occurrence changed in Outlook
 *   among the exceptions, and that occurrence is there.
 * - Every cancelled row's slot: Google keeps a deleted occurrence as a
 *   cancelled row and lists no exception for it; CalDAV can do the same with a
 *   `STATUS:CANCELLED` override.
 *
 * Slots match as the views match them (`slotMatcher`): exactly for a timed series,
 * by day for a series of days. An exception keeps its own spelling, a row's slot
 * is written as the instant it names; each slot comes once, in order. Rows of
 * other series are ignored.
 */
export function deletedSlots(
  master: SplittableEvent,
  rows: readonly RecurringEventLike[],
): string[] {
  const own = rows.filter((row) => overrideSeriesId(row) === master.id);
  const slotOf = (row: RecurringEventLike) => Date.parse(overrideRecurrenceIso(row) ?? '');
  const live = own
    .filter((row) => !row.cancelled)
    .map(slotOf)
    .filter((at) => Number.isFinite(at));
  const same = slotMatcher(master);
  const found: { iso: string; at: number }[] = [];
  const add = (iso: string, at: number) => {
    if (!found.some((slot) => same(slot.at, at))) found.push({ iso, at });
  };
  for (const iso of master.recurrence?.exceptions ?? []) {
    const at = Date.parse(iso);
    if (!Number.isFinite(at)) continue;
    if (live.some((slot) => same(slot, at))) continue;
    add(iso, at);
  }
  for (const row of own) {
    if (!row.cancelled) continue;
    const at = slotOf(row);
    if (Number.isFinite(at)) add(new Date(at).toISOString(), at);
  }
  // Instants, compared as numbers: two spellings of one instant are one.
  return found.sort((a, b) => a.at - b.at).map((slot) => slot.iso);
}

/** The changed occurrences of a series (`changedOccurrences`), by what a new
 *  series that cannot take them shows in their place. */
export interface ChangedOccurrences<E> {
  /** Their occurrence stands there again, at its usual time. */
  within: E[];
  /** Nothing: the rule has no occurrence there. A series ended earlier keeps
   *  the rows behind its new end at iCloud and Google, and the views show
   *  them. */
  outside: E[];
}

/**
 * The occurrences of this series that were changed on their own and still take
 * place, from its rows (`readSeriesRows`, or a series read whole). The
 * counterpart of `deletedSlots`: a cancelled row is a deletion and none of
 * these. `master` carries the rule the new series is written with; without one
 * there is no series they could be missing from.
 */
export function changedOccurrences<E extends RecurringEventLike>(
  master: RecurringEventLike,
  rows: readonly E[],
): ChangedOccurrences<E> {
  const found: ChangedOccurrences<E> = { within: [], outside: [] };
  if (!master.recurrence?.rrule) return found;
  // Exchange lists a changed occurrence's slot among the exceptions too.
  const rule = { ...master, recurrence: { ...master.recurrence, exceptions: [] } };
  for (const row of rows) {
    if (overrideSeriesId(row) !== master.id || row.cancelled) continue;
    const slot = overrideRecurrenceIso(row) ?? '';
    // A slot that cannot be read is counted as the ordinary case.
    const stands = !Number.isFinite(Date.parse(slot)) || seriesHasOccurrence(rule, slot);
    (stands ? found.within : found.outside).push(row);
  }
  return found;
}

/**
 * The arithmetic of a split, decided before anything is written.
 *
 * `rows` are the series' own rows besides the master (`readSeriesRows`); rows
 * of other series are ignored. They decide, with the master, whether anything
 * is shown before the cutoff.
 *
 * `null` when there is nothing to split: the master carries no rule at all, or
 * the cutoff is not a moment. A caller that gets `null` for an event it
 * believed was a series must NOT fall through to editing the whole series —
 * that moves every occurrence, which is the outcome the scope question exists
 * to prevent.
 */
export function planSeriesSplit<E extends SplittableEvent>(
  master: E,
  cutoffIso: string,
  rows: readonly RecurringEventLike[],
): SeriesSplitPlan | null {
  const recurrence = master.recurrence;
  if (!recurrence?.rrule) return null;
  const cutoff = new Date(cutoffIso);
  if (!Number.isFinite(cutoff.getTime())) return null;
  const zone = seriesZoneOf(master);

  // Occurrences the RULE generates strictly before the cutoff. Two subtleties:
  // (1) `expandEvent`'s range includes the end instant and the cutoff IS an
  // occurrence, so the range ends a millisecond earlier to exclude it;
  // (2) COUNT counts exdated slots too, so the expansion runs with the
  // exceptions cleared — otherwise an EXDATE before the cutoff undercounts and
  // the tail keeps a COUNT one too large.
  const occurrencesBefore = expandEvent(
    { ...master, recurrence: { ...recurrence, exceptions: [] } },
    { start: new Date(master.start), end: new Date(cutoff.getTime() - 1) },
  ).length;

  const { oldRule, newRule } = splitRRuleForEdit(
    recurrence.rrule,
    cutoff,
    occurrencesBefore,
    { allDay: master.all_day, tzid: zone, start: master.start },
  );
  // The EXDATEs from the cutoff on move to the tail with the occurrences they
  // suppress. Which side the cutoff's OWN slot falls on depends on the plan,
  // below. It can carry an exception only when the provider keeps that
  // occurrence as a row of its own — Exchange lists such slots among the
  // exceptions — because a deleted occurrence cannot have been opened.
  const tailWith = (keep: (at: number) => boolean): TailRecurrence => ({
    rrule: newRule,
    exceptions: (recurrence.exceptions ?? []).filter((x) =>
      keep(new Date(x).getTime()),
    ),
    tzid: zone,
  });

  // What the calendar shows of the HEAD — unlike the count above, which is
  // the rule's and feeds COUNT. The master's occurrences before the cutoff,
  // less its exceptions and the slots its own rows stand in for (the reading
  // the views make, `expandAll`), plus those rows that are not cancelled and
  // stand in for a slot before the cutoff: the ones a cut keeps. Nothing
  // there means no head: the cutoff is the first occurrence, or the series
  // starts off its own pattern, or every earlier occurrence was deleted. A
  // rule that cannot be read comes back as the master itself, so it counts as
  // a head and is cut as before.
  //
  // A row counts by its SLOT, not by where it was moved: a cut keeps the rows
  // of the slots before it and drops the others, wherever they are shown. A
  // series of days names its slot as a day, and another writer may have
  // spelled that day hours off its local midnight (decision 95), so a slot
  // counts as before only when it is at least half a day before the cutoff.
  const slotMargin = master.all_day ? 12 * 60 * 60 * 1000 : 0;
  const slotBefore = (row: RecurringEventLike) => {
    const at = Date.parse(overrideRecurrenceIso(row) ?? '');
    return Number.isFinite(at) && at < cutoff.getTime() - slotMargin;
  };
  const ownRows = rows.filter((row) => overrideSeriesId(row) === master.id);
  const headShown = expandAll([master as RecurringEventLike, ...ownRows], {
    start: new Date(master.start),
    end: new Date(cutoff.getTime() - 1),
  }).filter(
    (shown) => shown === master || isExpandedOccurrence(shown) || slotBefore(shown),
  ).length;
  const at = cutoff.getTime();
  if (headShown === 0) {
    // Written whole, in place: an exception on the cutoff's own slot stays, so
    // the occurrence the provider keeps there goes on standing in for it
    // (decision 122). Of the exceptions from the cutoff on, those a row stands
    // in for stay as they are; the others are deletions, and so is every
    // cancelled row's slot.
    const tail = tailWith((x) => x >= at - slotMargin);
    const same = slotMatcher(master);
    const deleted = deletedSlots(master, ownRows).filter((x) => Date.parse(x) >= at - slotMargin);
    const deletedAt = deleted.map((x) => Date.parse(x));
    return {
      kind: 'whole',
      tail,
      occurrencesBefore,
      deleted,
      standing: tail.exceptions.filter(
        (x) => !deletedAt.some((d) => same(d, Date.parse(x))),
      ),
    };
  }
  // A NEW series from the cutoff: the slot it starts on is the occurrence
  // being edited, and the cut drops the provider's row for it. An exception
  // there would hide the new series' first occurrence.
  //
  // It owns no rows of its own, so every occurrence the calendar shows
  // nothing for is an exception of it (`deletedSlots`) — a cancelled row's
  // slot included, a changed occurrence's slot not: the new series shows that
  // occurrence at its pattern time, with the new series' content. The old
  // series keeps its rows up to the cut. After it, a timed series loses them
  // with the truncate (Exchange drops them itself); an all-day series on
  // Google or CalDAV keeps them, because the adapters skip that cleanup for
  // days, so a changed all-day occurrence after the cut shows twice — the
  // head's row and the new series' occurrence. That was so before this rule
  // too, and it goes with the truncate, not here: keeping the exception for
  // it would take the changed occurrences of Exchange out of both halves.
  const after = (x: number) => (master.all_day ? x >= at + slotMargin : x > at);
  const deleted = deletedSlots(master, ownRows).filter((x) => after(Date.parse(x)));
  return {
    kind: 'cut',
    headRule: oldRule,
    tail: {
      rrule: newRule,
      exceptions: deleted,
      tzid: zone,
    },
    occurrencesBefore,
    deleted,
    standing: [],
  };
}

/** An occurrence with its day on its series' clock and on the device's. */
function slotOf(at: string, tzid: string | null | undefined, allDay: boolean): TailSlot {
  return {
    at,
    day: seriesDayKey(at, tzid, allDay),
    device_day: seriesDayKey(at, null, true),
  };
}

const HALF_DAY_MS = 12 * 60 * 60 * 1000;
const DAY_MS = 24 * 60 * 60 * 1000;
/** Past any series a calendar sensibly holds, as `firstOccurrenceFrom` reaches. */
const LONGEST_REACH_MS = 15_000 * DAY_MS;

/**
 * The rule of "this and all following" cannot move with its new date: it names
 * days a move by whole days would change the meaning of — the second Sunday,
 * the 30th, a rule for some months only (decision 193). Thrown before anything
 * is written; the surface says why, using `reason`, and the user chooses the
 * repeat themselves or changes only the one occurrence.
 */
export class TailShiftRefusedError extends Error {
  constructor(readonly reason: ShiftRefusal) {
    super(`the repeat rule cannot move with the new date or time: ${reason}`);
    this.name = 'TailShiftRefusedError';
  }
}

/** A rule of "this and all following", and where its start went. */
export interface TailRuleMove {
  /** The rule as it stands. */
  rrule: string;
  /**
   * The clock the series repeats on: its zone, and whether it is all-day; and
   * whether its own calendar stores a series' end as a date
   * (`endsByDateOf`), which an end the 105a guard reads as a cut is settled
   * on before it moves (`carriedEnd`, D4).
   */
  series: { tzid?: string | null; all_day: boolean; endsByDate: boolean };
  /**
   * The occurrence the rule names first: the cut, or the start the user set
   * the rule at.
   */
  from: string;
  /**
   * The start the edit is read against: the occurrence the editor was filled
   * from, or `from` itself.
   */
  opened: string;
  /** The start and the kind being written. */
  tail: { start: string; all_day: boolean };
  /** The target calendar's facts about zones (`calendarZoneFacts`), for a
   *  series that gets a time of day here; every default where not given. */
  calendar?: EventZoneCalendar | null;
  /** The zone a series that gets a time of day here starts on, where the
   *  editor's core names it (`SavedZones`, `null` for UTC); `calendar`'s
   *  default where not given. */
  zone?: string | null;
}

/**
 * The zone of the series written from the cut on: kept while it stays timed or
 * stays all-day (a continuation expands as its other half does), none once it
 * becomes all-day, and once it gets a time of day `gets`, the zone the editor's
 * core named for it (the one it took when all-day was switched off, H10), or
 * where none is given the zone a new event with a time of day gets, as the core
 * answers it (`deviceDefaultZone`, E1; DESIGN-series-time-zone.md, "Ganztägig
 * aus"): the device's, written canonically (117a), or UTC where the calendar
 * cannot store it (22a).
 */
function tailZone(
  zone: string | null | undefined,
  allDay: boolean,
  tailAllDay: boolean,
  calendar: EventZoneCalendar | null = null,
  gets?: string | null,
): string | null {
  if (tailAllDay === allDay) return zone ?? null;
  if (tailAllDay) return null;
  if (gets !== undefined) return gets;
  return deviceDefaultZone(calendar, deviceZoneFacts(deviceZoneName(), [])).zone;
}

/** A rule's UNTIL as written, when it ends by one. */
function untilOf(rrule: string): string | null {
  return /(?:^|[;:])\s*UNTIL=([^;]*)/i.exec(rrule)?.[1]?.trim() ?? null;
}

/** The rule with its UNTIL written as `value`. */
function withUntil(rrule: string, value: string): string {
  return rrule.replace(/((?:^|[;:])\s*UNTIL=)[^;]*/i, `$1${value}`);
}

/** The rule without its UNTIL: it repeats on, for as long as it is read. */
function withoutUntil(rrule: string): string {
  const [, prefix = '', body = ''] = /^(RRULE:)?(.*)$/is.exec(rrule.trim()) ?? [];
  return (
    prefix +
    body
      .split(';')
      .filter((part) => part.trim() !== '' && !/^\s*UNTIL=/i.test(part))
      .join(';')
  );
}

/**
 * Past this many occurrences from the cut the bound is moved, not counted: an
 * hourly rule a year ahead, a daily one into the next century. Counting them on
 * every change of a date in the editor cost seconds.
 */
const LONGEST_COUNT = 5_000;

/**
 * The moved rule with the bound that keeps the series as long as it was: the
 * new series ends on the occurrence in the place of the old one's last
 * (decision 194).
 *
 * `candidates` are the moved rule with its bound moved two ways: by whole
 * days, which keeps its spelling — the end of a day the repeat field writes, a
 * provider's date — and by the days and the new time of day. The first that
 * keeps as many occurrences as the old series had from `from` is it. Neither
 * does when the occurrences move by other steps than the start: a monthly rule
 * that begins anew on another day of the month moves each by another number of
 * days. (A date bound of a series that gets a time of day is that day at the
 * new time from the start: read at its midnight it ended the series a day
 * early — on the last occurrence, before it even started.) Then the bound is the new
 * series' own occurrence in that place, written the way its kind needs: a date
 * for an all-day series, a UTC time otherwise. All that only when the new
 * series starts on its own rule — places line up then — and within
 * `LONGEST_COUNT`; otherwise the last candidate is it: the bound moved by the
 * days and the new time.
 */
function keepingLength(
  rrule: string,
  candidates: readonly string[],
  series: { tzid: string | null; all_day: boolean },
  from: string,
  tail: { start: string; all_day: boolean; tzid: string | null },
): string {
  const last = candidates[candidates.length - 1];
  if (
    untilOf(rrule) == null ||
    untilOf(candidates[0]) == null ||
    /(?:^|[;:])\s*COUNT=/i.test(rrule)
  ) {
    return last;
  }
  const before = occurrenceCount(
    { start: from, all_day: series.all_day, recurrence: { rrule }, tzid: series.tzid },
    LONGEST_COUNT,
  );
  if (before == null || before === 0 || before > LONGEST_COUNT) return last;
  const newSeries = (rule: string) => ({
    start: tail.start,
    all_day: tail.all_day,
    recurrence: { rrule: rule },
    tzid: tail.tzid,
  });
  const open = newSeries(withoutUntil(candidates[0]));
  const first = nthOccurrence(open, 1);
  const same = slotMatcher(open);
  if (first == null || !same(Date.parse(first), Date.parse(tail.start))) return last;
  const keeping = candidates.find(
    (candidate) => occurrenceCount(newSeries(candidate), before) === before,
  );
  if (keeping !== undefined) return keeping;
  const end = nthOccurrence(open, before);
  if (end == null) return last;
  return withUntil(
    candidates[0],
    tail.all_day
      ? seriesDayKey(end, null, true).replace(/-/g, '')
      : new Date(end).toISOString().replace(/[-:]/g, '').replace(/\.\d{3}/, ''),
  );
}

/**
 * The rule "this and all following" writes when its start moved (decisions
 * 189, 192-194), through the core's `begin_series_anew`.
 *
 * - Its days move only when this edit moved the date, from `opened` to the new
 *   start (192). They move from `from`, so the rule names the new start:
 *   "every Monday" from a Monday the user put on Thursday is "every Thursday".
 *   Days are counted on the series' clock, where its rule is read — or on the
 *   device's days when the series switches between all-day and a time of day,
 *   as the core counts them then: an all-day start is the device's midnight,
 *   which another clock may put on the day before.
 * - A rule that names its days moves them, or is refused (193): the answer is
 *   `refused`, with the reason the surface says. One that names its times is
 *   refused for a new time of day as well.
 * - Its UNTIL moves so that the new series ends on the occurrence in the place
 *   of the old one's last (194, `keepingLength`). An end the 105a guard alone
 *   reads as a cut is settled first on the facts of the series' own calendar
 *   (`carriedEnd`, D4), so the move, the count and the candidates all see one
 *   end.
 *
 * Nothing moved gives the rule back as it was written.
 */
export function movedTailRule({
  rrule,
  series,
  from,
  opened,
  tail,
  calendar,
  zone: gets,
}: TailRuleMove): SeriesShift {
  const tzid = series.tzid ?? null;
  const allDay = series.all_day;
  const sameKind = tail.all_day === allDay;
  const dayNumber = (iso: string) =>
    Date.parse(sameKind ? seriesDayKey(iso, tzid, allDay) : seriesDayKey(iso, null, true)) /
    DAY_MS;
  const days =
    dayNumber(tail.start) === dayNumber(opened)
      ? 0
      : Math.round(dayNumber(tail.start) - dayNumber(from));
  // A time of day only while the series stays timed; the switch to or from
  // all-day is the zone's (`tailZone`).
  const timed = !allDay && !tail.all_day;
  const timeChanges =
    timed &&
    moveSeriesInstant(opened, tzid, false, 0, tail.start) !==
      moveSeriesInstant(opened, tzid, false, 0);
  const byDays = moveSeriesInstant(from, tzid, allDay, days);
  const byTime = moveSeriesInstant(from, tzid, allDay, days, timed ? tail.start : undefined);
  if (sameKind && Date.parse(byTime) === Date.parse(from)) {
    return { outcome: 'shifted', rrule };
  }
  const settled = carriedEnd(rrule, { start: from, allDay, tzid }, series.endsByDate);
  let moved = settled;
  if (days !== 0 || timeChanges) {
    const answer = shiftSeriesRule(
      settled,
      seriesDayKey(from, tzid, allDay),
      days,
      timeChanges,
      movedSeriesUntil(settled, tzid, allDay, from, byDays),
      { beginsAnew: true },
    );
    if (answer.outcome === 'refused') return answer;
    moved = answer.rrule;
  }
  const zone = tailZone(tzid, allDay, tail.all_day, calendar, gets);
  const candidates = [moved];
  // The bound moved by the new time of day too, where that is another one.
  const timedBound = movedSeriesUntil(settled, tzid, allDay, from, byTime);
  if (timedBound !== undefined && Date.parse(byTime) !== Date.parse(byDays)) {
    candidates.push(withUntil(moved, timedBound));
  }
  // A date bound on a series that gets a time of day: that day at the new
  // time, as a UTC time, which a timed series needs (RFC 5545 has the bound
  // take the start's kind). Read at its midnight it left out its own last day;
  // that day at the new time keeps every occurrence the date did, so it stands
  // in for it.
  const dateBound = /^(\d{4})(\d{2})(\d{2})$/.exec(untilOf(moved) ?? '');
  if (dateBound && allDay && !tail.all_day) {
    const boundDay = Date.UTC(Number(dateBound[1]), Number(dateBound[2]) - 1, Number(dateBound[3]));
    const startDay = Date.parse(seriesDayKey(tail.start, zone, false));
    const atTime = moveSeriesInstant(tail.start, zone, false, Math.round((boundDay - startDay) / DAY_MS));
    candidates.splice(
      0,
      candidates.length,
      withUntil(moved, new Date(atTime).toISOString().replace(/[-:]/g, '').replace(/\.\d{3}/, '')),
    );
  }
  return {
    outcome: 'shifted',
    rrule: keepingLength(settled, candidates, { tzid, all_day: allDay }, from, { ...tail, tzid: zone }),
  };
}

/**
 * The repeat and the zones of the series written from the cutoff on: the new
 * series of a split, or the series itself when "this and all following"
 * rewrites it whole (`kind: 'whole'`). Spread into the write as it is: the
 * zone is the event's, of its start and of its end (T1).
 *
 * - The rule: the series' own from the cutoff on, or the one the user set in
 *   the repeat field (`rule.form`, when `rule.touched` or it differs from
 *   `rule.opened`, what the field was filled with), its COUNT counted from the
 *   series' first occurrence as the field showed it (decision 121). A cleared
 *   field gives no rule: the edit writes a single event, which keeps the
 *   series' zones while it keeps its kind (F2) and gets none where it changes
 *   it; both editors write the core's zones over these, the desktop since
 *   2g-2c and the phone since 2g-3c, which give it the device's where it
 *   gets a time of day (E1).
 *   The series' own rule moves with a new date and time read against
 *   `opened` (`movedTailRule`, decisions 189, 192-194), and one that cannot
 *   throws {@link TailShiftRefusedError}.
 * - The zones: kept as they are while the series stays timed or stays
 *   all-day, the series' own end zone included (a continuation expands as its
 *   other half does, E7); none once it becomes all-day; the device's on both
 *   edges once it gets a time of day, as a created series does
 *   (DESIGN-series-time-zone.md, "Ganztägig aus"), or `zone` where the
 *   editor's core named it.
 * - The exceptions: the deleted occurrences (`plan.deleted`) go along with the
 *   edit — by their place when every occurrence moves with the date, the rule
 *   moved along included, by their day under a new rule or a rule that names
 *   its days and did not move — and the ones a row
 *   stands in for stay as spelled (`plan.standing`). Which goes where is the
 *   core's rule (`cal_core::tail_exceptions`); this expands both series for it,
 *   with each occurrence's day on its series' clock and on the device's,
 *   because the device's zone is this surface's to know.
 *
 * `tail` is the start and the kind of the row being written; `opened` the
 * start the edit is read against — the occurrence an editor was filled from,
 * the copy's own cutoff for a carry; `rule` only an editor passes — a carry
 * never changes the rule. `endsByDate` is whether the series' own calendar
 * stores its end as a date: the series' own rule is settled on it before it
 * is carried (`carriedEnd`, D1, D4), and so is the user's where it is written
 * to another calendar (`intoAnotherCalendar`). Throws when the door into the core is
 * missing (a phone library older than it), before anything is written.
 */
export function tailSeriesFor(input: {
  master: SplittableEvent;
  cutoffIso: string;
  plan: SeriesSplitPlan;
  tail: { start: string; all_day: boolean };
  opened?: string;
  rule?: { form: string | null; opened: string | null; touched?: boolean };
  /** The whole series, rewritten from its own start (`cutoffIso`, 198). */
  whole?: boolean;
  /** The target calendar's facts about zones (`calendarZoneFacts`), for a
   *  series that gets a time of day here; every default where not given. */
  calendar?: EventZoneCalendar | null;
  /** The zone a series that gets a time of day here starts on, where the
   *  editor's core names it; `calendar`'s default where not given. */
  zone?: string | null;
  /** Whether the master's own calendar stores a series' end as a date
   *  (`endsByDateOf`). */
  endsByDate: boolean;
  /** Whether the series is written to another calendar than the master's. */
  intoAnotherCalendar?: boolean;
}): TailSeries {
  const {
    master,
    cutoffIso,
    plan,
    tail,
    opened,
    rule,
    whole,
    calendar,
    zone: gets,
    endsByDate,
    intoAnotherCalendar,
  } = input;
  const ruleChanged =
    rule !== undefined && (rule.touched === true || rule.form !== rule.opened);
  let rrule = ruleChanged
    ? rule.form && ruleFromCut(rule.form, plan.occurrencesBefore)
    : plan.tail.rrule;
  // The tail keeps the master's zones while it stays timed or stays all-day,
  // its own end zone included (E7); it takes a new one where it changes kind
  // (`tailZone`). Without a rule it is a single event, which keeps them too
  // (F2) but takes none where it changes kind; both editors write the
  // core's zones over these (E1), the desktop since 2g-2c, the phone since
  // 2g-3c.
  const keepsZones = tail.all_day === master.all_day;
  if (!rrule) {
    return keepsZones
      ? { recurrence: null, tzid: plan.tail.tzid ?? null, end_tzid: master.end_tzid ?? null }
      : { recurrence: null, tzid: null, end_tzid: null };
  }
  const tzid = tailZone(plan.tail.tzid, master.all_day, tail.all_day, calendar, gets);
  const masterZone = seriesZoneOf(master);
  if (!ruleChanged) {
    rrule = carriedEnd(
      rrule,
      { start: cutoffIso, allDay: master.all_day, tzid: masterZone },
      endsByDate,
    );
  } else if (intoAnotherCalendar === true) {
    // The user's rule, as the field read it from the tail's start on the
    // series' clock: an end the 105a guard alone reads as a cut there (one
    // nobody retyped) is settled on the series' own calendar before another
    // calendar reads it (D4), as every carry is.
    rrule = carriedEnd(
      rrule,
      { start: tail.start, allDay: tail.all_day, tzid: masterZone },
      endsByDate,
    );
  }
  if (!ruleChanged && opened !== undefined) {
    const moved = movedTailRule({
      rrule,
      series: { tzid: masterZone, all_day: master.all_day, endsByDate },
      from: cutoffIso,
      opened,
      tail,
      calendar,
      zone: gets,
    });
    if (moved.outcome === 'refused') {
      throw new TailShiftRefusedError(moved.reason);
    }
    rrule = moved.rrule;
  }

  const cut = Date.parse(cutoffIso);
  const deletedAt = plan.deleted.map((x) => Date.parse(x)).filter((x) => Number.isFinite(x));
  let oldSlots: TailSlot[] = [];
  let tailSlots: TailSlot[] = [];
  if (deletedAt.length > 0 && Number.isFinite(cut) && master.recurrence) {
    // The old series' slots from the cutoff to its last deleted one, as its
    // rule generates them: the exceptions cleared, so a deletion has its place.
    // A series of days names a slot within half a day of it (decision 95).
    const last = Math.max(...deletedAt);
    const oldMargin = master.all_day ? HALF_DAY_MS : 0;
    oldSlots = expandEvent(
      { ...master, recurrence: { ...master.recurrence, exceptions: [] } },
      { start: new Date(cut - oldMargin), end: new Date(last + oldMargin) },
    ).map((occ) => slotOf(occ.start, masterZone, master.all_day));
    // The new series' occurrences, as many as the old slots and at least past
    // the last deleted day — the date may have moved either way. Widening, as
    // `firstOccurrenceFrom` does, until there are enough or the rule ends.
    const start = Date.parse(tail.start);
    const from = new Date(start - (tail.all_day ? HALF_DAY_MS : 0));
    const series: SplittableEvent = {
      id: 'tail',
      start: tail.start,
      end: tail.start,
      all_day: tail.all_day,
      recurrence: { rrule, exceptions: [] },
      tzid,
    };
    let span = Math.max(last, start) + Math.abs(start - cut) + 2 * DAY_MS - from.getTime();
    let found = -1;
    for (;;) {
      const expanded = expandEvent(series, { start: from, end: new Date(from.getTime() + span) });
      tailSlots = expanded.map((occ) => slotOf(occ.start, tzid, tail.all_day));
      if (
        tailSlots.length >= oldSlots.length ||
        tailSlots.length === found ||
        span >= LONGEST_REACH_MS
      ) {
        break;
      }
      found = tailSlots.length;
      span = Math.min(span * 4, LONGEST_REACH_MS);
    }
  }
  const answer = tailExceptions({
    old_slots: oldSlots,
    old_all_day: master.all_day,
    old_tzid: masterZone,
    old_rule: master.recurrence?.rrule ?? '',
    tail: tailSlots,
    tail_rule: rrule,
    tail_start: tail.start,
    tail_all_day: tail.all_day,
    tail_tzid: tzid ?? null,
    deleted: plan.deleted,
    standing: plan.standing,
    // A whole series rewritten from its own start (decision 198): read from
    // there, on its rule or off it, and its first occurrence may stay deleted.
    old_start: whole === true ? cutoffIso : undefined,
  });
  const zone = tzid ?? null;
  return {
    recurrence: { rrule, exceptions: answer.exceptions },
    tzid: zone,
    end_tzid: keepsZones ? (master.end_tzid ?? null) : zone,
  };
}

/**
 * A plan for a NEW series (decision 224): it owns no rows, so no exception
 * stays because a row stands in for it. An occurrence changed elsewhere comes
 * back at its usual time, with the new series' content.
 */
export function asNewSeries<P extends SeriesSplitPlan>(plan: P): P {
  return { ...plan, standing: [] };
}

/**
 * The recurrence a whole series is written with as a NEW series: moved to
 * another calendar, copied or duplicated with its rule and its start as they
 * are (decisions 224, 259). Its rule and its zone stay as they are stored. Its
 * exceptions are exactly its real deletions (`deletedSlots`): an exception no
 * row of it stands in for, every cancelled row's slot. An occurrence changed
 * elsewhere is no deletion and comes back at its usual time. Past ones too
 * (259): a provider that takes them with the series — CalDAV, the local store —
 * keeps every one, and one that removes them one by one after creating it
 * (Exchange, Google, Microsoft 365) writes those from today on
 * (`cal_core::deletions_from_today`, 263).
 *
 * Nothing moves, so each deletion stays where it is, as spelled: placed anew
 * through the split's expansion, a deletion of a first occurrence off the rule,
 * or every deletion of a rule the expander cannot read, was lost. An exception
 * that names no occurrence of the rule stays as before; it deletes nothing.
 *
 * `master` is the series' own row and `rows` its rows besides it
 * (`readSeriesRows`). An expanded occurrence or a provider's row for one
 * occurrence is not the series: its id names none of the rows, and every
 * occurrence changed elsewhere would read as deleted. Throws then, before
 * anything is written.
 *
 * `endsByDate` is whether the calendar it comes FROM stores a series' end as a
 * date (`endsByDateOf`): an end the 105a guard alone reads as a cut is settled
 * on that before it goes anywhere (`carriedEnd`, D1), so a calendar that reads
 * it otherwise never receives a cut that was really a date.
 */
export function newSeriesRecurrence<E extends SplittableEvent>(
  master: E,
  rows: readonly RecurringEventLike[],
  endsByDate: boolean,
): E['recurrence'] {
  const recurrence = master.recurrence;
  if (!recurrence?.rrule) return recurrence;
  if (isExpandedOccurrence(master) || overrideSeriesId(master) !== null) {
    throw new Error(`newSeriesRecurrence needs the series' own row, not ${master.id}`);
  }
  return {
    ...recurrence,
    rrule: carriedEnd(recurrence.rrule, endFacts(master), endsByDate),
    exceptions: deletedSlots(master, rows),
  };
}

/**
 * The series as it stands from the cutoff on.
 *
 * It starts at the cutoff and repeats by the plan's `tail`: the same pattern,
 * a COUNT less what the rule generated before, the exceptions from the cutoff
 * on. For a plan with no head and the usual case — the cutoff IS the series'
 * first occurrence — that is the master exactly. For a series that starts off
 * its own pattern, or whose earlier occurrences were all deleted, it is the
 * same appointment anchored where it is first seen, which is what a
 * whole-series edit then reads its change against. After a cut it is the new
 * series as the split would write it untouched, with the deletions after the
 * cut (`answeredTail` reads it so).
 */
export function seriesFromCut<E extends SplittableEvent & { end: string }>(
  master: E,
  plan: SeriesSplitPlan,
  cutoffIso: string,
): E {
  const cutoff = new Date(cutoffIso).getTime();
  const start = new Date(master.start).getTime();
  const sameStart = cutoff === start;
  const duration = new Date(master.end).getTime() - start;
  return {
    ...master,
    start: sameStart ? master.start : new Date(cutoff).toISOString(),
    end: sameStart ? master.end : new Date(cutoff + duration).toISOString(),
    recurrence: {
      ...master.recurrence,
      rrule: plan.tail.rrule,
      exceptions: plan.tail.exceptions,
    },
    tzid: plan.tail.tzid,
  };
}

/**
 * "This and all following" after a zone answer (K8,
 * DESIGN-event-time-zone.md, step 3.7): the tail as a series of its own,
 * moved onto the clock the answer chose, and the plan it is written by.
 * `undefined` where the rule's clock did not change (`ruleClock` null): the
 * tail is written as before.
 *
 * - The tail is read as stored (`seriesFromCut`: from the cut, with what is
 *   left of its COUNT and its exceptions from the cut on) and moved as a
 *   whole series is (`seriesAsAnswered`): the answer's start and rule, on
 *   the new clock.
 * - The core was asked with the series' rule as the repeat field shows it,
 *   its COUNT counted from the series' first occurrence (decision 121). That
 *   COUNT is cut here once, by the split's own `occurrencesBefore`, and the
 *   plan keeps that number, so a rule the editor hands `tailSeriesFor` as
 *   the user's is cut by the same (`ruleFromCut`) and never twice.
 * - Only the tail's own deletions and rows go along, as the split's plan
 *   counts them: after a cut those after it (the cut's own occurrence is
 *   the one the split writes anew), else from the cut on; a series of days'
 *   by half a day (decision 95). One before them is the head's, or where
 *   nothing shows before the cut an occurrence before the tail's: a changed
 *   one there would read as an occurrence before the tail, a deleted one
 *   could fall on the moved tail's first.
 * - They stand at their occurrences' new slots (the core's `movedSlots`,
 *   95a): a changed occurrence is no deletion, a cancelled one stays one, on
 *   the new clock. An occurrence the answer moved before the tail's start
 *   (as the rule says, where the rule's days do not follow its start: the
 *   start stays, and the occurrence it held moves to before it) is none of
 *   the tail any more: neither the series nor the plan names it, as a
 *   deletion or for its row. What the provider does with that row is the
 *   adapters' (95a, `occurrence_shift_minutes`). Without an answer
 *   (`answer` null) nothing moves: the tail keeps its instants on the new
 *   clock, as `seriesAsAnswered` keeps them, and so do its slots.
 * - The plan is the whole tail from its own start. After a cut the tail is a
 *   new series, which keeps no exception for a row (`asNewSeries`).
 *
 * - A copy's tail is asked of the core from its own cut (`zone_carry`, 3.8c):
 *   its verdict's rule counts from there already (`answerFromCut`), and is
 *   not cut again.
 *
 * The editors hand `series` to `tailSeriesFor` as the master, its start as
 * the cutoff and as the start the edit is read against, with `whole`; the
 * head is still cut by the split's own plan. Throws where the moved tail
 * cannot be planned (a rule the expander cannot read, which counts as an
 * occurrence before the tail), before anything is written: written on the
 * old clock instead, it would stand where nobody put it.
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
  /** The answer's rule counts its COUNT from the cut already (a copy's
   *  verdict, asked of its tail as stored), not from the series' first
   *  occurrence as the repeat field shows it. */
  answerFromCut?: boolean;
}): { series: E; plan: WholeSeriesPlan } | undefined {
  const { master, plan, cutoffIso, rows, answer, ruleClock, endsByDate, answerFromCut } = input;
  if (ruleClock === null || !master.recurrence?.rrule) return undefined;
  const stored = seriesFromCut(master, plan, cutoffIso);
  // The tail's own rows, as the plan counts its exceptions (see
  // `planSeriesSplit`).
  const cut = Date.parse(cutoffIso);
  const margin = master.all_day ? HALF_DAY_MS : 0;
  const tailOwns =
    plan.kind === 'cut'
      ? (slot: number) => (master.all_day ? slot >= cut + margin : slot > cut)
      : (slot: number) => slot >= cut - margin;
  const slotOf = (row: RecurringEventLike) => Date.parse(overrideRecurrenceIso(row) ?? '');
  const tailRows = rows.filter((row) => {
    const slot = slotOf(row);
    return Number.isFinite(slot) && tailOwns(slot);
  });
  const exceptions = stored.recurrence?.exceptions ?? [];
  const moves =
    answer === null
      ? []
      : (movedSlots({
          rrule: stored.recurrence?.rrule ?? '',
          start: stored.start,
          fromTzid: seriesZoneOf(stored),
          toTzid: ruleClock.tzid,
          endsByDate,
          movedMinutes: answer.movedMinutes,
          slots: [
            ...tailRows
              .map((row) => overrideRecurrenceIso(row))
              .filter((slot): slot is string => slot !== null),
            ...exceptions,
          ],
        }) ?? []);
  const movedTo = (slot: string) => moves.find((m) => Date.parse(m.from) === Date.parse(slot))?.to ?? slot;
  // A slot the answer moved before the tail's start names none of its
  // occurrences; read by the plan, a changed one would be a head. Before
  // means as the plan counts it: a series of days' by at least half a day.
  const startsAt = Date.parse(answer?.start ?? stored.start) - margin;
  const ofTail = (slot: string) => !(Date.parse(slot) < startsAt);
  const series = seriesAsAnswered(
    stored,
    answer && {
      ...answer,
      rrule:
        answerFromCut === true
          ? answer.rrule
          : ruleFromCut(answer.rrule, plan.occurrencesBefore),
      exceptions: exceptions.map(movedTo).filter(ofTail),
    },
    ruleClock,
  );
  const movedRows = rowsWithMovedSlots(tailRows, moves).filter(
    (row) => ofTail(overrideRecurrenceIso(row) ?? ''),
  );
  const whole = planSeriesSplit(series, series.start, movedRows);
  if (whole?.kind !== 'whole') {
    throw new Error(`the tail of ${master.id} cannot be planned on its new clock`);
  }
  const tailPlan: WholeSeriesPlan = { ...whole, occurrencesBefore: plan.occurrencesBefore };
  return { series, plan: plan.kind === 'cut' ? asNewSeries(tailPlan) : tailPlan };
}

/**
 * How "this and all following" moved the series' tail onto another clock,
 * for the carry to its copies (K5, K8; `zoneMoveOf` for a whole series): the
 * tail as stored (`seriesFromCut`) and as saved, where the session's zone
 * answers left its start and how far they moved its occurrences. `null`
 * where the tail's clock did not change or no answer was given, as for a
 * whole series. From the series' first occurrence (a `whole` plan) the tail
 * is the series, and so is the move.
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

/** What "delete this and all following" did. */
export type SeriesDeleteOutcome =
  /** The series ends just before the cutoff; the earlier occurrences stay. */
  | 'truncated'
  /** Nothing came before the cutoff: the whole series was deleted. */
  | 'deleted';

/** A "delete this and all following", once it is through. */
export interface FollowingDeleted<E> {
  outcome: SeriesDeleteOutcome;
  /** The series as it is shown, where its deletion waits for the provider. */
  shown: E | null;
  /** The deleted occurrences the cut brought back and that could not be deleted
   *  again (decision 253). */
  back?: readonly string[];
}

/**
 * The sentence for a "delete this and all following", by what it did.
 *
 * One table for every place that deletes from an occurrence — the editor, the
 * four views, the phone — so none of them says "the earlier ones stay" about a
 * series that had none and is gone.
 */
export function thisAndFutureDeletedKey(
  outcome: SeriesDeleteOutcome,
  notified: boolean,
): string {
  if (outcome === 'deleted') {
    return notified
      ? 'dialogs.event.thisAndFutureCancelledWhole'
      : 'dialogs.event.thisAndFutureDeletedWhole';
  }
  return notified
    ? 'dialogs.event.thisAndFutureCancelled'
    : 'dialogs.event.thisAndFutureDeleted';
}

/**
 * The first occurrence of this series that is not yet OVER at `fromIso`.
 *
 * The anchor of a split is the occurrence the user picked, and on that copy it
 * IS an occurrence. On another copy of the same appointment it need not be:
 * copies are separate series and may be patterned differently, so the honest
 * anchor for "and all following" over there is that copy's own next occurrence.
 *
 * "Not yet over" rather than "starting at or after": copies of one appointment
 * often start a little apart — the work copy at 09:00 and the private one at
 * 08:45 for the walk over — and by START alone the copy that is already
 * running at the cutoff counted as past. It was then cut a whole period late:
 * today's appointment stayed as it was and next week's carried the change.
 *
 * `null` when the series has none left — the copy ends before the cutoff, and
 * there is nothing to carry to it. Reported to the user rather than treated as
 * success, because a copy that silently kept its old shape is exactly the
 * contradiction a group exists to prevent.
 */
export function firstOccurrenceFrom<E extends SplittableEvent>(
  master: E,
  fromIso: string,
  rows: readonly RecurringEventLike[],
): string | null {
  const from = new Date(fromIso);
  if (!Number.isFinite(from.getTime())) return null;
  const duration = Math.max(
    0,
    new Date(master.end).getTime() - new Date(master.start).getTime(),
  );
  if (!master.recurrence?.rrule) {
    // A single event is its own only occurrence — and only if it is not over.
    return new Date(master.end).getTime() > from.getTime() ? master.start : null;
  }
  // Widening rather than one fixed window. A weekly series answers in the first
  // step; a three-yearly one would have fallen outside any horizon short enough
  // to keep the common case cheap, and "no occurrence" is not a harmless answer
  // here — it tells the carry this copy has nothing left, and the copy is
  // reported as one it could not do. The last step reaches forty years out,
  // past any series a calendar sensibly holds.
  //
  // The range starts one duration EARLIER than the cutoff because `expandEvent`
  // selects by start: an occurrence already running at the cutoff begins before
  // it, and it is the one being split at, not the next one.
  //
  // Which occurrences there ARE is what the calendar shows (decision 141): an
  // occurrence changed in Outlook is there although Exchange lists its slot
  // among the exceptions, and one Google deleted is gone although no
  // exception names it. So the series is read with its deleted slots
  // (`deletedSlots`), and an occurrence counts at its SLOT, not where it was
  // moved, as the plan cuts.
  const shown = {
    ...master,
    recurrence: { ...master.recurrence, exceptions: deletedSlots(master, rows) },
  };
  const DAY_MS = 24 * 60 * 60 * 1000;
  const searchFrom = new Date(from.getTime() - duration);
  for (const days of [400, 1_200, 4_000, 15_000]) {
    const horizon = new Date(from.getTime() + days * DAY_MS);
    const found = expandEvent(shown, { start: searchFrom, end: horizon }).find(
      (occ) => new Date(occ.start).getTime() + duration > from.getTime(),
    );
    if (found) return found.start;
  }
  return null;
}

/**
 * How close a copy's occurrence must stand to the changed one to be the same
 * appointment: less than twelve hours, as the zone carry pairs a copy's
 * occurrences with the series' (`PAIRING` in
 * `crates/cal-core/src/group_zone_carry.rs`). Copies of one appointment start
 * a little apart (08:45 for the walk over against 09:00); half a day apart,
 * they are two appointments.
 */
export const PAIRING_MS = 12 * 60 * 60 * 1000;

/** Whether two instants pair (`PAIRING_MS`). */
export function withinPairing(a: number, b: number): boolean {
  return Number.isFinite(a) && Number.isFinite(b) && Math.abs(a - b) < PAIRING_MS;
}

/** The local midnight of the device's day an instant names: a day of a
 *  series of days by its nearest local midnight (stored at midnight, a zone
 *  away or at noon, decision 95), a time of day by the day it falls on. */
function midnightNamed(at: number, allDay: boolean): Date {
  const d = new Date(at);
  const midnight = new Date(d.getFullYear(), d.getMonth(), d.getDate());
  if (!allDay) return midnight;
  const next = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1);
  return at - midnight.getTime() <= next.getTime() - at ? midnight : next;
}

/** The device's day an instant names (`midnightNamed`), as a key. */
function dayNamed(at: number, allDay: boolean): string {
  return localDateKey(midnightNamed(at, allDay));
}

/**
 * An occurrence put on the device's day another one names, keeping its own
 * kind (3.8b): a day of a series of days from that day's midnight, as many
 * days long as it was; a time of day at its own hour on that day, as long as
 * it was. In local calendar days, so a change of summer time keeps the day,
 * and the day is the one the other names, not where its move rounds to. Its
 * hour is the one its own clock shows: the zone `zone` names, as a drop onto
 * a day keeps it (`droppedOnDay`, K1), the device's where it names none, so a
 * change of summer time in only one of the two keeps the hour it was given.
 * `null` where an instant cannot be read.
 */
export function onDayNamedBy(
  own: { start: string; end: string; all_day: boolean; zone?: { tzid: string | null } | null },
  by: { start: string; all_day: boolean },
): { start: string; end: string } | null {
  const start = Date.parse(own.start);
  const end = Date.parse(own.end);
  const at = Date.parse(by.start);
  if (!Number.isFinite(start) || !Number.isFinite(end) || !Number.isFinite(at)) return null;
  const day = midnightNamed(at, by.all_day);
  if (own.all_day) {
    const days = Math.max(1, Math.round((end - start) / (24 * 60 * 60 * 1000)));
    const last = new Date(day.getFullYear(), day.getMonth(), day.getDate() + days);
    return { start: day.toISOString(), end: last.toISOString() };
  }
  return droppedOnDay(
    { start: own.start, end: own.end, all_day: false, tzid: own.zone?.tzid ?? null },
    localDateKey(day),
  );
}

/**
 * Where a copy goes when "Diesen und alle folgenden" turned the changed event
 * all-day or gave it times of day (3.8c): as many of the device's calendar
 * days from the changed event's new day as the copy's own cut (`cut`, of the
 * copy's kind `cutAllDay`) was days from the changed event before (`before`),
 * at the changed event's new hour on its own clock and its length, or from
 * midnight for its days (`onDayNamedBy`). The days are read as `pairs` reads
 * them: two times of day by the whole days nearest the time between them, so
 * a copy at 00:15 of a meeting at 23:45 the evening before is that meeting's
 * day; where either is all-day, by the device's days each names, so a copy
 * of the other kind is on its own day, not on a day a gap of hours rounds to.
 * A change of summer time between the two cuts keeps the hour. `null` where
 * an instant cannot be read.
 */
export function kindChangedOnto(input: {
  cut: string;
  cutAllDay: boolean;
  before: { start: string; all_day: boolean };
  after: { start: string; end: string; all_day: boolean; zone?: { tzid: string | null } | null };
}): { start: string; end: string } | null {
  const { cut, cutAllDay, before, after } = input;
  const at = Date.parse(cut);
  const stood = Date.parse(before.start);
  const now = Date.parse(after.start);
  if (!Number.isFinite(at) || !Number.isFinite(stood) || !Number.isFinite(now)) return null;
  const DAY_MS = 24 * 60 * 60 * 1000;
  // Two times of day pair by hours, not by the dates they fall on; two local
  // midnights differ by whole days but for the hour a change of summer time
  // between them takes away, which the rounding takes back.
  const days =
    !cutAllDay && !before.all_day
      ? Math.round((at - stood) / DAY_MS)
      : Math.round(
          (midnightNamed(at, cutAllDay).getTime() - midnightNamed(stood, before.all_day).getTime()) /
            DAY_MS,
        );
  const is = midnightNamed(now, after.all_day);
  const day = new Date(is.getFullYear(), is.getMonth(), is.getDate() + days);
  return onDayNamedBy(after, { start: day.toISOString(), all_day: true });
}

/** An occurrence's instant, and whether it is a day of a series of days. */
export interface PairedAt {
  at: number;
  allDay: boolean;
}

/**
 * Whether two occurrences stand for one appointment: less than `PAIRING_MS`
 * apart where both have times of day; on the same day of the device where
 * either is all-day, whatever its hour (an all-day copy of a meeting at
 * 15:00 is that day's, not the next one's, whose midnight is nearer).
 */
export function pairs(a: PairedAt, b: PairedAt): boolean {
  if (!Number.isFinite(a.at) || !Number.isFinite(b.at)) return false;
  return a.allDay || b.allDay
    ? dayNamed(a.at, a.allDay) === dayNamed(b.at, b.allDay)
    : withinPairing(a.at, b.at);
}

/**
 * The occurrence of this copy's series that stands for a changed occurrence
 * of another copy ("Nur diesen Termin", K9 to K11): its slot, and the row the
 * provider keeps for it where it was changed before (`null` for an occurrence
 * only the rule names).
 *
 * The copy's occurrence that pairs with `slotIso` (the changed occurrence's
 * slot, where the rule put it; `pairs`: less than `PAIRING_MS` apart, on the
 * same day where either is all-day), `slotAllDay` saying whether that rule's
 * series is a series of days: the earliest on the slot's day where it is,
 * else the nearest, the earlier on a tie.
 * An occurrence counts at its slot, not where it was moved, and is chosen
 * from the rule as it runs: where the calendar shows it deleted (decision
 * 141: `deletedSlots`, a cancelled row too), it pairs with nothing, rather
 * than hand its place to a neighbour of a series that repeats within a day.
 *
 * `null` where the copy has none that near (another pattern, deleted there,
 * further away), where it has no rule, or where `slotIso` names no instant:
 * the copy gets nothing, and is named (K11).
 */
export function pairedOccurrence<E extends SplittableEvent, R extends RecurringEventLike>(
  master: E,
  slotIso: string,
  rows: readonly R[],
  slotAllDay: boolean,
): { slot: string; row: R | null } | null {
  const slot = Date.parse(slotIso);
  if (!Number.isFinite(slot) || !master.recurrence?.rrule) return null;
  const changed = { at: slot, allDay: slotAllDay };
  // A day and a half either side holds every occurrence on the slot's day.
  const reach = 3 * PAIRING_MS;
  const near = expandEvent(
    { ...master, recurrence: { ...master.recurrence, exceptions: [] } },
    { start: new Date(slot - reach), end: new Date(slot + reach) },
  )
    .map((occ) => Date.parse(occ.start))
    .filter((at) => pairs({ at, allDay: master.all_day }, changed))
    .sort((a, b) => (slotAllDay ? a - b : Math.abs(a - slot) - Math.abs(b - slot) || a - b))[0];
  if (near === undefined) return null;
  const same = slotMatcher(master);
  const deleted = deletedSlots(master, rows).some((iso) => {
    const at = Date.parse(iso);
    return Number.isFinite(at) && same(at, near);
  });
  if (deleted) return null;
  // The row the provider keeps there, live: a cancelled one's slot is among
  // the deleted ones and paired with nothing above.
  const row =
    rows.find((candidate) => {
      if (candidate.cancelled || overrideSeriesId(candidate) !== master.id) return false;
      const at = Date.parse(overrideRecurrenceIso(candidate) ?? '');
      return Number.isFinite(at) && same(at, near);
    }) ?? null;
  return { slot: new Date(near).toISOString(), row };
}

/**
 * The three writes a split needs, in the caller's own terms.
 *
 * Deliberately narrow: the shaping of the rows is the caller's business (a copy
 * keeps its colour, its reminders and its calendar, and only the caller knows
 * what the user just typed), while the ORDER, the notify flag and the recovery
 * are the same everywhere and belong to `writeSeriesSplit`.
 */
export interface SeriesSplitIo<Created> {
  /**
   * What waits of the master arrives (`settleEvent`), and nobody else has changed it:
   * both halves are made from it as it was opened. Otherwise nothing is written;
   * refused at the cut, the new series would be deleted again, and its guests would
   * hear of both.
   */
  settle(): Promise<unknown>;
  /** Create the tail series with this recurrence, keeping the zone verbatim. */
  createTail(recurrence: TailRecurrence): Promise<Created>;
  /**
   * Write the master back ending just before the cutoff.
   *
   * Must pass the notify flag on, and must ask the adapter to drop provider-side
   * overrides in the dropped tail — a cross-client single-occurrence change
   * synced in as its own RECURRENCE-ID row otherwise survives the truncation and
   * ghosts against the new series.
   */
  truncate(headRule: string): Promise<unknown>;
  /**
   * Delete the tail `createTail` just made.
   *
   * Called only when the truncate certainly changed nothing. Must carry the
   * SAME notify flag as `createTail`: attendees invited to the new series have
   * to hear that it is gone again.
   */
  removeTail(created: Created): Promise<unknown>;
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

/**
 * A split that was written: the new series, and whether the old one certainly
 * ends before the cutoff.
 *
 * `unsure` when cutting the old one short failed in a way that may have
 * reached the provider (decision 144). The new series stands either way, so
 * the caller treats it as written — its private reminders, its colour, its
 * group — and says that the series may show twice from the cutoff, with what
 * went wrong (`failure`), instead of that it changed (decision 145).
 */
export type SeriesSplitWritten<Created> =
  | { tail: Created; headCut: 'done' }
  | { tail: Created; headCut: 'unsure'; failure: unknown };

/** Marks a thrown error after which the series may show twice. */
const MAYBE_SHOWN_TWICE = Symbol.for('aperio.seriesSplit.maybeShownTwice');

/** Marks a refused cut after which the new series was deleted again. */
const TAIL_REMOVED = Symbol.for('aperio.seriesSplit.tailRemoved');

/**
 * Whether this failure may have left the series showing TWICE from the cutoff.
 *
 * The ordinary failure of a split changes nothing: the tail could not be
 * created, or the truncate was refused and the tail deleted again, and the
 * caller reports an error over an untouched calendar. But when the tail could
 * not be deleted after all, it may stand next to the old series, which runs
 * through the cutoff. That is a different thing to tell the user, and
 * reporting it as "not changed" would be the opposite of true.
 */
export function seriesMaybeShownTwice(err: unknown): boolean {
  return (
    typeof err === 'object' &&
    err !== null &&
    (err as Record<symbol, unknown>)[MAYBE_SHOWN_TWICE] === true
  );
}

/**
 * Whether this failure left the new series standing beside the old one because
 * the provider created it and could neither complete it nor delete it again
 * (decisions 203, 210): a series created in steps whose deletions failed. A
 * case of {@link seriesMaybeShownTwice}, with its own sentence: it is the new
 * part that may stand, not a cut that may not have landed.
 */
export function seriesTailMayStand(err: unknown): boolean {
  return seriesMaybeShownTwice(err) && eventWriteLeftover(err) !== null;
}

/**
 * Whether this failure came after the new series was created and deleted
 * again, because cutting the old one was refused. Where the new series invited
 * its attendees, they got its cancellation too, which the sentence says (212).
 */
export function seriesTailRemoved(err: unknown): boolean {
  return (
    typeof err === 'object' &&
    err !== null &&
    (err as Record<symbol, unknown>)[TAIL_REMOVED] === true
  );
}

/** The failure as thrown, marked: an object carries the mark itself. */
function markedShownTwice(err: unknown): unknown {
  return marked(err, MAYBE_SHOWN_TWICE);
}

function marked(err: unknown, mark: symbol): unknown {
  const carrier =
    typeof err === 'object' && err !== null ? err : new Error(String(err));
  (carrier as Record<symbol, unknown>)[mark] = true;
  return carrier;
}

/**
 * Create the tail, then truncate — and delete the tail if the truncate was
 * refused.
 *
 * The failure path is the reason this is one function. Deleting the series
 * just created is an exact undo, but only when the truncate certainly changed
 * nothing (`writeNeverLanded`): after a failure that may have reached the
 * provider, deleting the tail would leave a series that ends at the cutoff,
 * every appointment from there on gone. So then both stay (decision 144), and
 * the split is returned as written, with the old series' cut `unsure`
 * (decision 145): thrown, it would invite the caller to write it again, and
 * the new series would stand twice.
 *
 * A refused truncate throws its ORIGINAL failure — it is what the caller is
 * waiting for, and a second message about a failed repair would bury it. When
 * the tail could not be deleted either, that is marked on it, so the caller
 * can say the series may show twice (`seriesMaybeShownTwice`); when it was,
 * that is marked too (`seriesTailRemoved`). Where neither the truncate nor the
 * deletion got a connection, the split is returned as written, so that what the
 * caller keeps with the new series is kept.
 *
 * A tail the provider created and could neither complete nor delete again (a
 * series created in steps, decisions 203, 210) is marked the same way and
 * nothing else is done: the old series stays uncut, and the adapter already
 * tried to delete the new one (`seriesTailMayStand`).
 */
export async function writeSeriesSplit<Created>(
  io: SeriesSplitIo<Created>,
  plan: SeriesCutPlan,
): Promise<SeriesSplitWritten<Created>> {
  // The type already refuses a plan with no head; this refuses one that got
  // past it. Truncating such a series writes a rule that ends before it
  // starts — the deleted series that goes on ringing (decision 118).
  if ((plan as SeriesSplitPlan).kind !== 'cut') {
    throw new Error(
      'A series with nothing before the cutoff is not split: it is written whole.',
    );
  }
  await io.settle();
  let tail: Created;
  try {
    tail = await io.createTail(plan.tail);
  } catch (err) {
    if (eventWriteLeftover(err)) throw markedShownTwice(err);
    throw err;
  }
  try {
    await io.truncate(plan.headRule);
  } catch (err) {
    if (!writeNeverLanded(err)) return { tail, headCut: 'unsure', failure: err };
    try {
      await io.removeTail(tail);
    } catch (undo) {
      // Without a connection neither got through, and the new series stands:
      // it is written whole, as where the cut may have landed.
      if (neverSent(err) && neverSent(undo)) return { tail, headCut: 'unsure', failure: err };
      throw markedShownTwice(err);
    }
    throw marked(err, TAIL_REMOVED);
  }
  return { tail, headCut: 'done' };
}
