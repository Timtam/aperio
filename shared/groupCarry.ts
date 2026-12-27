// Carrying a change to the other copies (DESIGN-event-groups.md, Stufe 2) —
// this surface's door into `cal_core::group_carry`.
//
// A group says several events mean the same appointment. When the appointment
// moves, all of them have to move — that is the second thing groups are for,
// after not being read out four times. Doing it by hand is what the feature
// exists to end: whoever forgets a copy has calendars that contradict each
// other and finds out when somebody turns up at the wrong time.
//
// Two things are deliberately narrow, and both are decided in the core now.
//
// WHICH FIELDS travel: what the appointment IS (title, when, where, what it
// says), and nothing that is a property of the copy. Reminders above all — the
// private copy usually exists precisely because it has a reminder the work one
// does not, and carrying those across would delete the reason for the copy.
// Colour, calendar and attendees are per-copy for the same kind of reason.
//
// WHICH MEMBERS travel: only those Aperio may write. A colleague's calendar is
// read-only, and the design is explicit that "carry to all" must SAY which
// members it could not do rather than skip them quietly — otherwise it
// produces exactly the contradiction it set out to prevent.
//
// The core answers with FIELD VALUES, never with rows: a caller's own row
// carries far more than these fields, and the core has no business knowing
// about them. The door lays the answer over what the caller already holds,
// which is also what keeps a copy's reminder untouched. An event's zones are
// named and never copied: each copy is asked how it takes them (`zoneCarry`
// for a series copy where the series' start changed, both edges, below;
// `zonesOntoCopy` in `eventZoneForm` for every other edge).

import type { EventGroup } from './eventGroups';
import {
  endsByDateOf,
  isProviderOverride,
  seriesIdOf,
  seriesZoneOf,
  type RecurringEventLike,
} from './recurrence';
import { calendarZoneFacts, zonesOntoCopy } from './eventZoneForm';
import { occurrenceWrite, type ExceptionCalendar } from './occurrenceWrite';
import {
  answeredTail,
  firstOccurrenceFrom,
  kindChangedOnto,
  onDayNamedBy,
  pairedOccurrence,
  pairs,
  planSeriesSplit,
  seriesFromCut,
  tailSeriesFor,
  TailShiftRefusedError,
  type SeriesCutPlan,
  type TailSeries,
} from './seriesSplit';
import type { ShiftRefusal } from './generated/ShiftRefusal';
import {
  calendarZonesOf,
  occurrenceZonesToSave,
  type EventZones,
  type ZoneMove,
} from './seriesZoneForm';
import { zoneCityName } from './zoneFormText';
import { type OccurrenceTarget, occurrencesAfterCut, timesStand } from './writtenAnew';
import { canonicalZone, seriesClockZone } from './seriesClock';
import type { CopyZones } from './generated/CopyZones';
import type { EventZoneDevice } from './generated/EventZoneDevice';

// The wire types are generated from `cal_core::group_carry` by
// `cargo xtask ts-types`; nothing here mirrors them by hand, so a field the
// Rust side renames is a type error on this side, not a silent `undefined`.
export type { CarryableFields } from './generated/CarryableFields';
export type { CarriedZone } from './generated/CarriedZone';
export type { CarryField } from './generated/CarryField';
export type { CarryTarget } from './generated/CarryTarget';
export type { CarryPlan } from './generated/CarryPlan';
export type { CopyFacts } from './generated/CopyFacts';
export type { SeriesFacts } from './generated/SeriesFacts';
export type { ZoneCarry } from './generated/ZoneCarry';
export type { ZoneCarryQuestion } from './generated/ZoneCarryQuestion';
export type { ZoneCarryRefusal } from './generated/ZoneCarryRefusal';
import type { CarriedZone } from './generated/CarriedZone';
import type { CarryableFields } from './generated/CarryableFields';
import type { CarryField } from './generated/CarryField';
import type { CarryPlan } from './generated/CarryPlan';
import type { CarryTarget } from './generated/CarryTarget';
import type { ZoneCarry } from './generated/ZoneCarry';
import type { ZoneCarryQuestion } from './generated/ZoneCarryQuestion';
import type { ZoneCarryRefusal } from './generated/ZoneCarryRefusal';

/**
 * Which occurrences an edit — and therefore its carry — is about.
 *
 * `series` updates each copy's row. `occurrence` writes the edit into each
 * copy's own matching occurrence (3.9b, `occurrenceCarryFor`): inside its
 * series where its calendar keeps a changed occurrence, else carved out at
 * its own slot; a single copy near it as that single; nothing where its
 * series has none there. `future` splits each copy's own series at the
 * same point, the way the anchor's was split — an update there would move
 * EVERY occurrence of that copy because one of them was edited, which is the
 * outcome the scope question exists to prevent.
 *
 * A caller-side discriminator: it decides WHICH rule to ask, so it stays here.
 */
export type CarryScope = 'series' | 'occurrence' | 'future';

/** This surface's door into `cal_core::group_carry`. */
export interface GroupCarryRules {
  planCarryJson(inputJson: string): string;
  occurrenceCarryFieldsJson(inputJson: string): string;
  futureCarryFieldsJson(inputJson: string): string;
  carryOntoFieldsJson(inputJson: string): string;
  /** What one copy gets when a series' zone change is carried to it
   *  (`cal_core::zone_carry`): a question as JSON in, the answer as JSON
   *  out. */
  zoneCarryJson(questionJson: string): string;
}

let installedRules: GroupCarryRules | null = null;

/** Bind this surface's door into the core. */
export function installGroupCarryRules(rules: GroupCarryRules): void {
  installedRules = rules;
}

function rules(): GroupCarryRules {
  if (installedRules === null) {
    // Loud, not a local fallback. A fallback here would be the second
    // implementation all over again, and its failure is the one this feature
    // exists to prevent: calendars that contradict each other, found out when
    // somebody turns up at the wrong time.
    throw new Error(
      'group carry used before installGroupCarryRules() — the surface must ' +
        'bind its door into cal_core::group_carry at startup',
    );
  }
  return installedRules;
}

/** The carried fields, and nothing of the caller's own row. The zones go
 *  only where the caller set them (a timed event's, E12, E7); a row without
 *  them sends none. */
function onlyCarryable(fields: CarryableFields): CarryableFields {
  return {
    title: fields.title,
    start: fields.start,
    end: fields.end,
    all_day: fields.all_day,
    location: fields.location ?? null,
    description: fields.description ?? null,
    ...(fields.zone
      ? { zone: { tzid: fields.zone.tzid ?? null, end_tzid: fields.zone.end_tzid ?? null } }
      : {}),
  };
}

/**
 * What carrying this edit to the group's other copies would do.
 *
 * Decided from the data, before the question is even asked: with nothing
 * changed there is nothing to carry and no reason to ask, and with every other
 * member read-only the honest answer is "this cannot be carried" rather than a
 * dialog that does nothing.
 *
 * `anchor` is the copy that was edited — it is excluded, having been saved
 * already. `isWritable` and `titleOf` are the two things only a surface knows,
 * so the door resolves them per member before crossing.
 */
export function planCarry(
  group: EventGroup,
  anchor: { calendar_id: string; event_id: string },
  before: CarryableFields,
  after: CarryableFields,
  isWritable: (calendarId: string) => boolean,
  titleOf: (calendarId: string, eventId: string) => string,
): CarryPlan {
  const answer = rules().planCarryJson(
    JSON.stringify({
      members: group.members.map((m) => ({
        calendar_id: m.calendar_id,
        event_id: m.event_id,
        title: titleOf(m.calendar_id, m.event_id),
        writable: isWritable(m.calendar_id),
      })),
      anchor_calendar_id: anchor.calendar_id,
      anchor_event_id: anchor.event_id,
      before: onlyCarryable(before),
      after: onlyCarryable(after),
    }),
  );
  return JSON.parse(answer) as CarryPlan;
}

/** Whether the plan is worth asking the user about at all. */
export function worthCarrying(plan: CarryPlan): boolean {
  return plan.worth_carrying;
}

/**
 * The row a carried OCCURRENCE edit writes on a member's occurrence, inside
 * its series or carved out in its place (`occurrenceCarryFor`, K9, which the
 * carry dialogs ask since 3.9b).
 *
 * The row written is NOT the anchor's — it is the member's own occurrence
 * with the carried fields laid over it. So a private copy keeps its own
 * reminder, its own colour and its own calendar; what travels is what the
 * appointment IS. `master` is the row the occurrence is read from (the
 * series, or the provider's row for an occurrence changed before),
 * `occurrenceIso` where that occurrence starts.
 *
 * `null` when the occurrence instant cannot be read: this copy could not be
 * carried, and the caller reports it rather than writing a row at an instant
 * nobody chose.
 */
export function occurrenceCarryRow<T extends CarryableFields>(
  master: T,
  occurrenceIso: string,
  after: CarryableFields,
  changed: readonly CarryField[],
): T | null {
  const answer = rules().occurrenceCarryFieldsJson(
    JSON.stringify({
      master: onlyCarryable(master),
      at: occurrenceIso,
      before: onlyCarryable(master),
      after: onlyCarryable(after),
      changed,
    }),
  );
  const fields = JSON.parse(answer) as CarryableFields | null;
  return fields == null ? null : ({ ...master, ...fields } as T);
}

/**
 * The row a carried "this and all following" edit creates in a member's calendar.
 *
 * Unlike `occurrenceCarryRow` this one carries the MOVE, not the instant — "and
 * all following" cuts each copy at ITS own next occurrence, which need not be
 * the anchor's. The whole reasoning, and the two narrowings for all-day copies,
 * are in `cal_core::group_carry::future_carry_fields`.
 *
 * An edit that turned the anchor all-day or gave it times of day is no move a
 * copy could repeat: the copy takes the anchor's new hour on the anchor's
 * clock (its `zone`) and its length, or its days from midnight, on the
 * device's calendar day as many days from the anchor's new one as its cut was
 * from the anchor's (`kindChangedOnto`, 3.8c). Before, an all-day copy
 * turning timed began at midnight and lasted a day.
 *
 * `null` when the cut point cannot be read, nor, where the kind changed, the
 * anchor's start before or its start and end after. The TypeScript this
 * replaces THREW there, abandoning the rest of the carry mid-loop rather than
 * reporting the one copy; `futureCarryFor` answers it as `unreadable`, which
 * the dialogs name like a failure and offer again.
 */
export function futureCarryRow<T extends CarryableFields>(
  master: T,
  anchorIso: string,
  before: CarryableFields,
  after: CarryableFields,
  changed: readonly CarryField[],
): T | null {
  const kindChanged = changed.includes('all_day') && before.all_day !== after.all_day;
  const placed = kindChanged
    ? kindChangedOnto({ cut: anchorIso, cutAllDay: master.all_day, before, after })
    : null;
  if (kindChanged && placed === null) return null;
  const answer = rules().futureCarryFieldsJson(
    JSON.stringify({
      master: onlyCarryable(master),
      at: anchorIso,
      before: onlyCarryable(before),
      after: onlyCarryable(after),
      // Its times are placed above where the kind changed.
      changed: kindChanged ? changed.filter((field) => field !== 'start' && field !== 'end') : changed,
    }),
  );
  const fields = JSON.parse(answer) as CarryableFields | null;
  return fields == null ? null : ({ ...master, ...fields, ...placed } as T);
}

/**
 * Apply the carried fields onto one member's own current values.
 *
 * A member keeps everything else it has — its calendar, its colour, and above
 * all its reminders. Only what the appointment IS travels.
 */
export function carryOnto<T extends CarryableFields>(
  member: T,
  after: CarryableFields,
  changed: readonly CarryField[],
): T {
  const answer = rules().carryOntoFieldsJson(
    JSON.stringify({
      master: onlyCarryable(member),
      at: '',
      before: onlyCarryable(member),
      after: onlyCarryable(after),
      changed,
    }),
  );
  return { ...member, ...(JSON.parse(answer) as CarryableFields) } as T;
}

// ─── One occurrence, carried to its copies (3.8: K5, K9 to K12) ────────────
//
// DESIGN-event-time-zone.md, stage 3. "Nur diesen Termin" changed one
// occurrence; each copy gets the change at ITS occurrence that stands for it
// (`pairedOccurrence`): inside its series where its calendar keeps a changed
// occurrence, else carved out (K9, `occurrenceWrite`); a single copy near
// that occurrence as the single it is (K10); a series with none there gets
// nothing (K11). Until now every copy was carved out at the changed
// occurrence's slot, which wrote a second event beside a single copy, a new
// one into a series without that occurrence, and a duplicate beside a copy
// at another hour.

/** A copy as "Nur diesen Termin" carries to it: its row as read (a series'
 *  master, or a single), with the fields the carry lays over. */
type OccurrenceCopy = CarryableFields &
  RecurringEventLike & {
    all_day: boolean;
    zones_read_only?: boolean;
  };

/**
 * What "Nur diesen Termin" writes to one copy, decided before anything is
 * written; one answer for the offer and the carry.
 *
 * - `in-place`: update the occurrence through `id`, as a single
 *   (`recurrence: null`); it stays in its series.
 * - `carve-out`: put a standalone event with `row` in its place, then skip
 *   `slot` in the series `seriesId`.
 * - `single`: the copy is a single near the occurrence (K10); update it by
 *   its own id.
 * - `none`: nothing is written, and the copy is named: it has no occurrence
 *   there (K11), or the instant its row is built at names none.
 *
 * `row` is the copy's occurrence with the carried fields laid over it, its
 * own colour and reminders kept; `zones` the zones to write on it; `verdict`
 * the core's (`zonesOntoCopy`), for the offer's sentences.
 */
export type OccurrenceCarry<T> =
  | {
      kind: 'in-place';
      id: string;
      slot: string;
      /** What `row` was made from: the changed occurrence, or the series it is one of. */
      from: T;
      row: T;
      zones: EventZones;
      verdict: CopyZones;
    }
  | {
      kind: 'carve-out';
      seriesId: string;
      slot: string;
      row: T;
      zones: EventZones;
      verdict: CopyZones;
    }
  | { kind: 'single'; row: T; zones: EventZones; verdict: CopyZones }
  | { kind: 'none'; reason: 'no_occurrence' | 'unreadable' };

/** The zones to write: the verdict's where it names some, else the ones the
 *  occurrence or the single stood on, as read (E6, T9). */
function zonesToWrite(
  verdict: CopyZones,
  from: { tzid?: string | null; end_tzid?: string | null; all_day: boolean },
  row: { all_day: boolean },
): EventZones {
  if (verdict.outcome === 'changed' || verdict.outcome === 'onDefault') {
    return { tzid: verdict.tzid, end_tzid: verdict.end_tzid };
  }
  return occurrenceZonesToSave({ row: from, allDay: row.all_day, openedAllDay: from.all_day });
}

/**
 * What "Nur diesen Termin" writes to one copy (see `OccurrenceCarry`).
 *
 * `copy` is the copy as read, `rows` its series' rows besides the master
 * (`readSeriesRows`; none for a single), `calendar` its calendar's row, `slot`
 * the changed occurrence's slot, and `slotAllDay` whether the series it
 * belongs to is all-day: the slot is where that series' rule put it, so the
 * series says whether it names a day, not the occurrence (one made all-day
 * earlier still stands at a timed rule's slot). `before`, `after` and
 * `changed` are the plan's: `before` the changed occurrence as it stood
 * (where a single copy an earlier carry moved with it stands). The copy's
 * occurrence keeps its own times unless the edit changed them, and then
 * takes the changed occurrence's instants, both edges (`occurrenceCarryRow`);
 * where it is of the other kind, all-day against a time of day, it goes to
 * the day the changed occurrence now stands on, keeping its own kind, its
 * own hour on its own clock (the zone its `zone` names) and its own length
 * (`onDayNamedBy`). The zones are the core's verdict on that occurrence
 * (`zonesOntoCopy`, K5, K9, E11, K12). `device` is this device, for a single
 * turning timed (K12).
 */
export function occurrenceCarryFor<T extends OccurrenceCopy>(input: {
  copy: T;
  slot: string;
  slotAllDay: boolean;
  rows: readonly T[];
  calendar: (ExceptionCalendar & Parameters<typeof calendarZoneFacts>[0]) | null | undefined;
  before: CarryableFields;
  after: CarryableFields;
  changed: readonly CarryField[];
  device?: EventZoneDevice;
}): OccurrenceCarry<T> {
  const { copy, slot, slotAllDay, rows, calendar, before, after, device } = input;
  const at = Date.parse(slot);
  if (!Number.isFinite(at)) return { kind: 'none', reason: 'unreadable' };
  // A changed time is the appointment's new instants, both edges: one edge
  // laid over a copy at its own hour could end before it starts.
  const times = input.changed.some((field) => field === 'start' || field === 'end');
  const changed: readonly CarryField[] = times
    ? [...new Set<CarryField>([...input.changed, 'start', 'end'])]
    : input.changed;
  const carried = { after: after.zone ?? null, changed, repeats: false };
  // A copy's occurrence of the other kind than the changed one ends cannot
  // take its instants: an all-day row at 16:00, a meeting stretched from
  // midnight to midnight. It goes to the day the changed one now stands on,
  // as it is: the day pairs the two kinds (`pairs`), not a move rounded to
  // days, which a same-day move to the evening would round to the next.
  const build = (row: T, own: string): T | null => {
    if (!times || changed.includes('all_day') || row.all_day === after.all_day) {
      return occurrenceCarryRow(row, own, after, changed);
    }
    const kept = occurrenceCarryRow(
      row,
      own,
      after,
      changed.filter((field) => field !== 'start' && field !== 'end'),
    );
    const placed = kept && onDayNamedBy(kept, after);
    return kept && placed && { ...kept, ...placed };
  };
  if (!copy.recurrence?.rrule) {
    // A single is its own only occurrence: the same appointment where it
    // stands near the changed one (K10), or near where that stood before
    // this edit (an earlier carry moved it there). Not near where it stands
    // now: a single there stands for another occurrence (round 2 of 3.9b),
    // and a retry after this carry's own lost write counts it as written
    // (the dialogs).
    const own = Date.parse(copy.start);
    if (!Number.isFinite(own)) return { kind: 'none', reason: 'unreadable' };
    const single = { at: own, allDay: copy.all_day };
    const near =
      pairs(single, { at, allDay: slotAllDay }) ||
      pairs(single, { at: Date.parse(before.start), allDay: before.all_day });
    if (!near) return { kind: 'none', reason: 'no_occurrence' };
    const row = build(copy, copy.start);
    if (row === null) return { kind: 'none', reason: 'unreadable' };
    const verdict = zonesOntoCopy(carried, copy, calendar, null, device);
    return { kind: 'single', row, zones: zonesToWrite(verdict, copy, row), verdict };
  }
  const paired = pairedOccurrence(copy, slot, rows, slotAllDay);
  if (paired === null) return { kind: 'none', reason: 'no_occurrence' };
  // The occurrence as it stands: the provider's row where it was changed
  // before, else the series at its slot.
  const kept = paired.row;
  const built = kept === null ? build(copy, paired.slot) : build(kept, kept.start);
  if (built === null) return { kind: 'none', reason: 'unreadable' };
  const from = kept ?? copy;
  const write = occurrenceWrite({
    row: kept ?? copy,
    occurrence: paired.slot,
    calendar,
    scope: 'occurrence',
  });
  // Never `series` here: the scope is one occurrence and the slot is read.
  if (write.kind === 'series') return { kind: 'none', reason: 'unreadable' };
  const verdict = zonesOntoCopy(
    carried,
    { ...from, recurrence: null },
    calendar,
    { in_place: write.kind === 'in-place' },
    device,
  );
  const zones = zonesToWrite(verdict, from, built);
  if (write.kind === 'in-place') {
    return {
      kind: 'in-place',
      id: write.id,
      slot: paired.slot,
      from,
      row: { ...built, id: write.id, recurrence: null },
      zones,
      verdict,
    };
  }
  return {
    kind: 'carve-out',
    seriesId: write.seriesId,
    slot: paired.slot,
    row: { ...built, recurrence: null },
    zones,
    verdict,
  };
}

/** What "Nur diesen Termin" does to one copy, as plain data for the offer
 *  and the route: `OccurrenceCarry`'s kind, or why it writes nothing. */
export type OccurrenceKind = 'in-place' | 'carve-out' | 'single' | 'no_occurrence' | 'unreadable';

/** Each copy's kind as read before the offer (3.9b), keyed by
 *  `carryTargetKey`, the core's verdict on the changed occurrence's zones
 *  for each copy that has an occurrence there (3.9c), and whether the
 *  series the changed occurrence belongs to is all-day (`seriesAllDayOf`),
 *  which the carry asks each copy again with. A copy whose read failed has
 *  no kind: the carry reads it again. */
export interface OccurrenceCopiesAsked {
  slotAllDay: boolean;
  kinds: Record<string, OccurrenceKind>;
  verdicts: Record<string, CopyZones>;
}

/** `OccurrenceCarry` as plain data (`OccurrenceKind`). */
export function occurrenceKindOf(carry: OccurrenceCarry<unknown>): OccurrenceKind {
  return carry.kind === 'none' ? carry.reason : carry.kind;
}

/**
 * Whether the series the changed occurrence belongs to is all-day, the
 * `slotAllDay` of `occurrenceCarryFor`. An occurrence the editor opened from
 * the series carries the series' own; one the provider keeps changed says
 * its own, so its series is read (`read`), and where that read fails or
 * finds none, the occurrence's own is taken.
 */
export async function seriesAllDayOf<E extends RecurringEventLike & { all_day: boolean; calendar_id: string }>(
  row: E,
  read: (eventId: string, calendarId: string) => Promise<{ all_day: boolean } | null | undefined>,
): Promise<boolean> {
  if (!isProviderOverride(row)) return row.all_day;
  try {
    return (await read(seriesIdOf(row), row.calendar_id))?.all_day ?? row.all_day;
  } catch {
    return row.all_day;
  }
}

/**
 * What "Nur diesen Termin" does to each copy, asked before the offer opens
 * (3.9b, K9 to K11): each copy as read, with its series' rows
 * (`rowsOf`, none for a single), through `occurrenceCarryFor`, and how its
 * occurrence takes the changed one's zones (3.9c). A copy whose reads fail
 * has no kind; the carry reads it again.
 */
export async function occurrenceCopiesBeforeOffer<T extends OccurrenceCopy>(input: {
  plan: Pick<CarryPlan, 'changed' | 'targets'>;
  slot: string;
  slotAllDay: boolean;
  before: CarryableFields;
  after: CarryableFields;
  calendarOf: (
    calendarId: string,
  ) => (ExceptionCalendar & Parameters<typeof calendarZoneFacts>[0]) | null | undefined;
  read: (eventId: string, calendarId: string) => Promise<T | null | undefined>;
  rowsOf: (copy: T) => Promise<readonly T[]>;
  device: EventZoneDevice;
}): Promise<OccurrenceCopiesAsked> {
  const { plan, slot, slotAllDay, before, after, calendarOf, read, rowsOf, device } = input;
  const kinds: Record<string, OccurrenceKind> = {};
  const verdicts: Record<string, CopyZones> = {};
  for (const target of plan.targets) {
    try {
      const copy = await read(target.event_id, target.calendar_id);
      if (copy == null) continue;
      const rows = copy.recurrence?.rrule ? await rowsOf(copy) : [];
      const carry = occurrenceCarryFor({
        copy,
        slot,
        slotAllDay,
        rows,
        calendar: calendarOf(target.calendar_id),
        before,
        after,
        changed: plan.changed,
        device,
      });
      const key = carryTargetKey(target);
      kinds[key] = occurrenceKindOf(carry);
      if (carry.kind !== 'none') verdicts[key] = carry.verdict;
    } catch {
      // No kind: the carry reads this copy again.
    }
  }
  return { slotAllDay, kinds, verdicts };
}

/** Whether "Nur diesen Termin" writes anything to a copy's occurrence
 *  (3.9c): a field besides the zones changed, which its occurrence gets
 *  whatever its zones, or it gets zones of its own (`changed`, or a new
 *  event's, K12). A refused zone, or zones it stands on already, with
 *  nothing else changed, leave it as it is. */
export function occurrenceWrites(verdict: CopyZones, changed: readonly CarryField[]): boolean {
  return (
    verdict.outcome === 'changed' ||
    verdict.outcome === 'onDefault' ||
    changed.some((field) => field !== 'start_zone' && field !== 'end_zone')
  );
}

/**
 * The offer of "Nur diesen Termin" (3.9b, 3.9c), from each copy's kind and
 * zone verdict as read before it (`OccurrenceCopiesAsked`); `after` is the
 * changed occurrence after its save.
 *
 * A copy with no occurrence that stands for the changed one (K11) is named
 * once and never written. A copy without a kind or a verdict, or whose
 * occurrence cannot be read, is a target: the carry reads it again and
 * reports it. Of the others, a copy is a target where its occurrence gets
 * something (`occurrenceWrites`); one whose calendar refuses the zone stays
 * a target either way and is named with its reason (146a), so the carry
 * says it written without the zone or not changed; one that turns timed on
 * a new event's zone is named with it (K12), unless that zone is the
 * changed occurrence's clock. Its times go with the changed occurrence's
 * whatever its zone, so no copy keeps its times (`timesStay`). Nothing to
 * say at all, where every copy stands on the zones already, nothing else
 * changed, no copy was skipped and every copy has an occurrence there. No
 * copy to write: the offer can only close.
 */
export function occurrenceOffer(
  plan: CarryPlan,
  asked: Pick<OccurrenceCopiesAsked, 'kinds' | 'verdicts'>,
  after: Pick<CarryableFields, 'zone'>,
): ZoneOffer {
  const others = plan.changed.some((field) => field !== 'start_zone' && field !== 'end_zone');
  const targets: CarryTarget[] = [];
  const refused: ZoneOffer['refused'] = [];
  const onDefault: ZoneOffer['onDefault'] = [];
  const noOccurrence: CarryTarget[] = [];
  let written = 0;
  let everyUnchanged = true;
  for (const target of plan.targets) {
    const key = carryTargetKey(target);
    const kind = asked.kinds[key];
    if (kind === 'no_occurrence') {
      noOccurrence.push(target);
      continue;
    }
    const verdict = asked.verdicts[key];
    if (kind === undefined || kind === 'unreadable' || verdict === undefined) {
      everyUnchanged = false;
      targets.push(target);
      written += 1;
      continue;
    }
    if (verdict.outcome !== 'unchanged') everyUnchanged = false;
    const writes = occurrenceWrites(verdict, plan.changed);
    if (verdict.outcome === 'onDefault' && !onDefaultOnItsClock(verdict, after.zone)) {
      onDefault.push({ target, verdict });
    }
    if (verdict.outcome === 'refused') refused.push({ target, verdict });
    if (writes || verdict.outcome === 'refused') targets.push(target);
    if (writes) written += 1;
  }
  return {
    from: 'occurrences',
    targets,
    refused,
    timesStay: false,
    notASeries: [],
    aSeries: [],
    onDefault,
    days: [],
    noOccurrence,
    ruleCannotMove: [],
    changedLost: [],
    nothingToCarry: written === 0,
    // A copy with no occurrence there is named once (K11), even where no
    // other copy needs anything.
    silent: everyUnchanged && !others && plan.skipped.length === 0 && noOccurrence.length === 0,
  };
}

// ─── A series' zone, carried to its copies (stage 13) ─────────────────────
//
// DESIGN-series-time-zone.md, section 23b; decisions 143a to 146a. The zone
// goes in the one carry question, first among the changes (143a). Each
// writable copy is asked of the core before the offer opens, and again in
// the carry loop: how it takes the zone, or why it cannot. A copy that
// cannot still gets its title, location and description (146a).

/** A copy's refusal of the zone, `not_a_series` included. */
export type ZoneCarryRefused = Extract<ZoneCarry, { outcome: 'refused' }>;

/** A refusal the offer names with its reason: a series that does not get
 *  the zone (146a). A copy that is no series there is named apart
 *  (`ZoneOffer.notASeries`). */
export type ZoneSeriesRefused = ZoneCarryRefused & {
  reason: Exclude<ZoneCarryRefusal, 'not_a_series'>;
};

/**
 * What one copy gets when a series' zone change is carried to it
 * (`cal_core::zone_carry`): unchanged, the copy as written on its new clock
 * with how far its occurrences move (`shiftMinutes`) and how many days for
 * the zone (`zoneDays`, negative is earlier), or refused with a reason.
 * One rule for the offer and the carry, so both name the same reason.
 */
export function zoneCarry(question: ZoneCarryQuestion): ZoneCarry {
  return JSON.parse(rules().zoneCarryJson(JSON.stringify(question))) as ZoneCarry;
}

/** A copy as the carry reads it, and the calendar it is in. */
interface CopyRow {
  start: string;
  end: string;
  all_day: boolean;
  recurrence?: { rrule: string; exceptions?: string[] | null } | null;
  tzid?: string | null;
  end_tzid?: string | null;
}
type CopyCalendar = OccurrenceTarget &
  Parameters<typeof calendarZonesOf>[0] &
  Parameters<typeof endsByDateOf>[0] &
  Parameters<typeof calendarZoneFacts>[0];

/**
 * What one copy, as just read, gets from a series' zone move: the core's
 * verdict (`zoneCarry`) on the copy's own facts and its calendar's (the
 * zones it stores, whether it stores an end as a date, keeps an end zone of
 * its own, can take a zone away). The offer asks it of every copy before it
 * opens, the carry again of the copy it is about to write, so both name the
 * same reason. `today` is the surface's clock.
 */
export function zoneVerdictFor(
  move: ZoneMove,
  copy: CopyRow,
  calendar: CopyCalendar,
  today: string,
): ZoneCarry {
  const facts = calendarZoneFacts(calendar);
  return zoneCarry({
    ...move,
    copy: {
      rrule: copy.recurrence?.rrule ?? null,
      start: copy.start,
      end: copy.end,
      exceptions: copy.recurrence?.exceptions ?? [],
      tzid: seriesZoneOf(copy),
      endTzid: copy.recurrence ? (copy.end_tzid ?? null) : null,
      allDay: copy.all_day,
    },
    timeZones: calendarZonesOf(calendar),
    endsByDate: endsByDateOf(calendar),
    endZone: facts?.end_zone ?? true,
    clearsZone: facts?.clears_zone ?? true,
    today,
  });
}

// ─── This and all following, carried to its copies (3.8: K5, K8, K13) ─────
//
// DESIGN-event-time-zone.md, stage 3. "Diesen und alle folgenden" cut the
// series at an occurrence; each copy is cut at its own first occurrence not
// yet over there (`firstOccurrenceFrom`) and gets the change from that cut
// on, as before. Where the tail moved onto another clock (K8), each copy's
// own tail is asked of the core as a whole series' copy is (`zone_carry`,
// K5, 143a), the series and the copy each from its own cut, and written on
// the clock it answers. A single copy gets your own move and the texts, not
// the zone (K13, K4). Where no clock moved, an end changed alone (E7) or a
// turn to times of day (T10, K12) is judged as for a series' copy
// (`zonesOntoCopy`).

/** A copy as "Diesen und alle folgenden" carries to it: its row as read. */
type FutureCopy = OccurrenceCopy & { end: string; tzid?: string | null; end_tzid?: string | null };

/** The verdict on a copy's zones, for the offer's sentences: the core's on
 *  its tail where the tail moved onto another clock (`zoneVerdictFor`, a
 *  `ZoneCarry`: where `zoneMove` was given), else on its edges
 *  (`zonesOntoCopy`, a `CopyZones`). */
export type FutureZoneVerdict = ZoneCarry | CopyZones;

/**
 * What "Diesen und alle folgenden" writes to one copy, decided before
 * anything is written; one answer for the offer and the carry. `cut` is
 * where the copy is cut, its own first occurrence not over at the series'.
 *
 * Every copy with an occurrence from the cut is written, also where no field
 * reaches it (its zone refused or already as the tail's, and no text
 * changed): it is cut there as before, so it joins the tail's group with the
 * rows the carry writes, rather than stay with the series' head.
 *
 * - `single`: the copy is a single; update it by its own id with `row`, on
 *   `zones`.
 * - `whole`: nothing of the copy comes before its cut, so its whole series is
 *   rewritten in place with `row` (decision 118); `shiftMinutes` is how far
 *   its occurrences move (95a, `occurrence_shift_minutes`): its zone
 *   answer's whole shift, a date moved after the answer included; zero
 *   without one.
 * - `split`: create `row` as the copy's new series from the cut, and cut its
 *   old one short by `plan` (`splitSeries`).
 * - `none`: nothing is written. `no_occurrence`: the copy has none left at
 *   the cut (K11); `unreadable`: the cut or the copy's own times cannot be
 *   read, nor the series' times its row is placed by (the zone answers'
 *   `appliedStart` and the times before them for a single, the times before
 *   and after where the series turned all-day or got times of day), or its
 *   split cannot be planned; `rule_cannot_move`: its rule cannot move with
 *   its tail's new date (`rule`, decision 193).
 *
 * `row` is the copy with the carried fields laid over it, its own colour and
 * reminders kept; a series' with the repeat and the zones it is written
 * with, a single's with its zones as read: a single is written on `zones`.
 */
export type FutureCarry<T> =
  | { kind: 'single'; cut: string; row: T; zones: EventZones; verdict: FutureZoneVerdict }
  | { kind: 'whole'; cut: string; row: T; shiftMinutes: number; verdict: FutureZoneVerdict }
  | {
      kind: 'split';
      cut: string;
      plan: SeriesCutPlan;
      row: T;
      verdict: FutureZoneVerdict;
      /** The occurrences after the cut that were changed on their own and go along with
       *  the new part, and how many do not (`occurrencesAfterCut`). */
      changed: T[];
      lost: number;
    }
  | { kind: 'none'; reason: 'no_occurrence' | 'unreadable'; verdict: null }
  | {
      kind: 'none';
      reason: 'rule_cannot_move';
      rule: ShiftRefusal;
      verdict: FutureZoneVerdict | null;
    };

/**
 * What "Diesen und alle folgenden" writes to one copy (see `FutureCarry`).
 *
 * `copy` is the copy as read, `rows` its series' rows besides the master
 * (`readSeriesRows`), `calendar` its calendar's row, `cutoffIso` where the
 * series was cut. `before`, `after` and `changed` are the plan's; `repeats`
 * whether the tail still repeats after its save (a cleared rule writes it as
 * a single, and a series copy then does not get its zones, K4). `zoneMove`
 * is how the tail moved onto another clock (`tailZoneMove`), `null` where it
 * did not; `today` the surface's clock, `device` this device, for a single
 * turning timed (K12).
 *
 * - The tail moved onto another clock: a series copy's tail is asked of the
 *   core from its cut (`zoneVerdictFor` on `seriesFromCut`) and written as
 *   it answers, through `answeredTail` (its COUNT cut once), with the texts.
 *   Refused or already there, it gets the texts only, from its cut, and
 *   keeps its times and zone (146a). A single gets the move you made after
 *   the zone answers, measured from the series as they left it (its start
 *   at `appliedStart`, its length as it was), and the texts; the zone is
 *   refused (`not_a_series`, K13).
 * - Otherwise each copy gets the edit from its cut (`futureCarryRow`), and
 *   its tail the zones the core names for it (`zonesOntoCopy`): an end
 *   changed alone (E7), or the changed series' zones where it turns timed
 *   with it (T10). A series turning timed whose calendar cannot take them
 *   stays all-day and gets the texts only (K12); a single turning timed
 *   with a series gets a new event's zone (K4, K12).
 *
 * Throws where `answeredTail` cannot plan a tail the core answered for,
 * before anything is written.
 */
export function futureCarryFor<T extends FutureCopy>(input: {
  copy: T;
  cutoffIso: string;
  rows: readonly T[];
  calendar: CopyCalendar;
  before: CarryableFields;
  after: CarryableFields;
  changed: readonly CarryField[];
  repeats: boolean;
  zoneMove: ZoneMove | null;
  today: string;
  device?: EventZoneDevice;
}): FutureCarry<T> {
  const { copy, cutoffIso, rows, calendar, before, after, changed, repeats, zoneMove, today, device } =
    input;
  const unreadable = { kind: 'none', reason: 'unreadable', verdict: null } as const;
  const readable = (...isos: string[]) => isos.every((iso) => Number.isFinite(Date.parse(iso)));
  // An instant nobody can read names no cut: an error, not a copy without
  // occurrences (K11).
  if (!readable(cutoffIso, copy.start, copy.end)) return unreadable;
  const cut = firstOccurrenceFrom(copy, cutoffIso, rows);
  if (cut === null) return { kind: 'none', reason: 'no_occurrence', verdict: null };
  const carried = { after: after.zone ?? null, changed, repeats };
  const texts = textFields(changed);

  if (!copy.recurrence?.rrule) {
    // A single is its own only occurrence. After zone answers it gets the
    // move made after them, measured from where they left the series: its
    // start at `appliedStart`, its length as it was. What they moved is not
    // yours, so a start or an end they alone moved does not count (K13).
    let from = before;
    let own = changed;
    if (zoneMove !== null) {
      if (!readable(zoneMove.appliedStart, before.start, before.end)) return unreadable;
      const start = Date.parse(zoneMove.appliedStart);
      from = {
        ...before,
        start: zoneMove.appliedStart,
        end: new Date(start + Date.parse(before.end) - Date.parse(before.start)).toISOString(),
      };
      const moved = (a: string, b: string) => Date.parse(a) !== Date.parse(b);
      own = [
        ...changed.filter((field) => field !== 'start' && field !== 'end'),
        ...(moved(after.start, from.start) ? (['start'] as const) : []),
        ...(moved(after.end, from.end) ? (['end'] as const) : []),
      ];
    }
    const row = futureCarryRow(copy, cut, from, after, own);
    if (row === null) return unreadable;
    if (zoneMove !== null) {
      const verdict = zoneVerdictFor(zoneMove, copy, calendar, today);
      return { kind: 'single', cut, row, zones: zonesToWrite({ outcome: 'unchanged' }, copy, row), verdict };
    }
    const verdict = zonesOntoCopy(carried, copy, calendar, null, device);
    return { kind: 'single', cut, row, zones: zonesToWrite(verdict, copy, row), verdict };
  }

  const plan = planSeriesSplit(copy, cut, rows);
  if (plan === null) return unreadable;
  const endsByDate = endsByDateOf(calendar);
  const facts = calendarZoneFacts(calendar);
  // They stand in for the copy's own occurrences: none goes along where those move.
  const afterCut = (cutPlan: SeriesCutPlan, written: T): { changed: T[]; lost: number } => {
    const { changed: along, loss } = occurrencesAfterCut({
      master: copy,
      plan: cutPlan,
      cutoffIso: cut,
      rows,
      stands: timesStand(seriesFromCut(copy, cutPlan, cut), written),
      target: calendar,
    });
    return { changed: along, lost: loss.changed + loss.outside };
  };
  const shaped = (
    row: T,
    series: TailSeries,
    verdict: FutureZoneVerdict,
    shiftMinutes = 0,
  ): FutureCarry<T> => {
    const written = { ...row, ...series };
    return plan.kind === 'whole'
      ? { kind: 'whole', cut, row: written, shiftMinutes, verdict }
      : { kind: 'split', cut, plan, row: written, verdict, ...afterCut(plan, written) };
  };
  // A rule that cannot move with its tail's new date (decision 193) is this
  // copy's answer, named with its reason, as the carry has always named it.
  const orRefused = (verdict: FutureZoneVerdict, write: () => FutureCarry<T>): FutureCarry<T> => {
    try {
      return write();
    } catch (err) {
      if (err instanceof TailShiftRefusedError) {
        return { kind: 'none', reason: 'rule_cannot_move', rule: err.reason, verdict };
      }
      throw err;
    }
  };
  // The texts only, from the cut on: its times and zones stay (146a).
  const textsOnly = (verdict: FutureZoneVerdict): FutureCarry<T> => {
    const row = futureCarryRow(copy, cut, before, after, texts);
    if (row === null) return unreadable;
    return orRefused(verdict, () =>
      shaped(
        row,
        tailSeriesFor({
          master: copy,
          cutoffIso: cut,
          plan,
          tail: { start: row.start, all_day: row.all_day },
          opened: cut,
          endsByDate,
          calendar: facts,
        }),
        verdict,
      ),
    );
  };

  if (zoneMove !== null) {
    const verdict = zoneVerdictFor(zoneMove, seriesFromCut(copy, plan, cut), calendar, today);
    if (verdict.outcome !== 'changed') return textsOnly(verdict);
    return orRefused(verdict, () => {
      // Its tail on the clock the core chose, from its own cut: the
      // verdict's rule counts from there already.
      const answered = answeredTail({
        master: copy,
        plan,
        cutoffIso: cut,
        rows,
        answer: {
          start: verdict.start,
          rrule: verdict.rrule,
          exceptions: verdict.exceptions,
          movedMinutes: verdict.shiftMinutes,
        },
        ruleClock: { tzid: verdict.tzid },
        endsByDate,
        answerFromCut: true,
      });
      // Never: the copy has a rule, and the clock is named.
      if (answered === undefined) return unreadable;
      const series = tailSeriesFor({
        master: answered.series,
        cutoffIso: answered.series.start,
        plan: answered.plan,
        tail: { start: answered.series.start, all_day: answered.series.all_day },
        opened: answered.series.start,
        whole: true,
        endsByDate,
      });
      const row = { ...carryOnto(answered.series, after, texts), start: verdict.start, end: verdict.end };
      return shaped(
        row,
        { ...series, tzid: verdict.tzid, end_tzid: verdict.end_tzid },
        verdict,
        verdict.shiftMinutes,
      );
    });
  }

  // No clock moved: the edges an end changed alone (E7) or a turn to times
  // of day (T10) give its tail, as the core judges a series' copy.
  const verdict = zonesOntoCopy(carried, seriesFromCut(copy, plan, cut), calendar, null, device);
  const turnsTimed = changed.includes('all_day') && copy.all_day && !after.all_day;
  // A series whose calendar cannot take the zones of the times it would get
  // stays all-day, and gets the texts only (K12).
  if (turnsTimed && verdict.outcome === 'refused') return textsOnly(verdict);
  const row = futureCarryRow(copy, cut, before, after, changed);
  if (row === null) return unreadable;
  const zones =
    verdict.outcome === 'changed' ? { tzid: verdict.tzid, end_tzid: verdict.end_tzid } : null;
  return orRefused(verdict, () => {
    const series = tailSeriesFor({
      master: copy,
      cutoffIso: cut,
      plan,
      tail: { start: row.start, all_day: row.all_day },
      opened: cut,
      endsByDate,
      calendar: facts,
      ...(zones === null ? {} : { zone: zones.tzid }),
    });
    return shaped(row, zones === null ? series : { ...series, ...zones }, verdict);
  });
}

/** What "Diesen und alle folgenden" does to one copy, as plain data for the
 *  offer and the route (3.9d): `FutureCarry`'s kind, or why it writes
 *  nothing. */
export type FutureKind =
  | 'single'
  | 'whole'
  | 'split'
  | 'no_occurrence'
  | 'unreadable'
  | 'rule_cannot_move';

/** Each copy's kind as read before the offer (3.9d), keyed by
 *  `carryTargetKey`; the core's verdict on its zones for each copy that has
 *  one; why its rule cannot move with its tail's new date, for each copy
 *  whose rule cannot (decision 193); and whether the tail still repeats
 *  after its save, which the carry asks each copy again with. A copy whose
 *  read failed has no kind: the carry reads it again. */
export interface FutureCopiesAsked {
  repeats: boolean;
  kinds: Record<string, FutureKind>;
  verdicts: Record<string, FutureZoneVerdict>;
  rules: Record<string, ShiftRefusal>;
  /** How many occurrences changed on their own a copy loses with the cut, for each that
   *  loses some. */
  lost: Record<string, number>;
}

/** `FutureCarry` as plain data (`FutureKind`). */
export function futureKindOf(carry: FutureCarry<unknown>): FutureKind {
  return carry.kind === 'none' ? carry.reason : carry.kind;
}

/**
 * What "Diesen und alle folgenden" does to each copy, asked before the offer
 * opens (3.9d): each copy as read, with its series' rows (`rowsOf`, none for
 * a single), through `futureCarryFor` from the changed series' cut, so that
 * the offer names a copy with no occurrence from there and one whose rule
 * cannot move once, and the ones that do not get the zones with their
 * reason. A zone picked for the tail (`zoneMove`, K8) is asked of each copy
 * as `zone_carry` asks a series' copy, from its own cut (K5, 143a); a single
 * gets your own move only (K13). A copy `futureCarryFor` cannot plan is kept
 * as `unreadable`; one whose reads fail has no kind. Either is offered, and
 * the carry reads it again.
 */
export async function futureCopiesBeforeOffer<T extends FutureCopy>(input: {
  plan: Pick<CarryPlan, 'changed' | 'targets'>;
  cutoffIso: string;
  before: CarryableFields;
  after: CarryableFields;
  repeats: boolean;
  zoneMove: ZoneMove | null;
  calendarOf: (calendarId: string) => CopyCalendar;
  read: (eventId: string, calendarId: string) => Promise<T | null | undefined>;
  rowsOf: (copy: T) => Promise<readonly T[]>;
  today: string;
  device: EventZoneDevice;
}): Promise<FutureCopiesAsked> {
  const { plan, cutoffIso, before, after, repeats, zoneMove, calendarOf, read, rowsOf, today, device } =
    input;
  const kinds: Record<string, FutureKind> = {};
  const verdicts: Record<string, FutureZoneVerdict> = {};
  const rules: Record<string, ShiftRefusal> = {};
  const lost: Record<string, number> = {};
  for (const target of plan.targets) {
    try {
      const copy = await read(target.event_id, target.calendar_id);
      if (copy == null) continue;
      const rows = copy.recurrence?.rrule ? await rowsOf(copy) : [];
      const carry = futureCarryFor({
        copy,
        cutoffIso,
        rows,
        calendar: calendarOf(target.calendar_id),
        before,
        after,
        changed: plan.changed,
        repeats,
        zoneMove,
        today,
        device,
      });
      const key = carryTargetKey(target);
      kinds[key] = futureKindOf(carry);
      if (carry.verdict !== null) verdicts[key] = carry.verdict;
      if (carry.kind === 'none' && carry.reason === 'rule_cannot_move') rules[key] = carry.rule;
      if (carry.kind === 'split' && carry.lost > 0) lost[key] = carry.lost;
    } catch {
      // No kind: the carry reads this copy again.
    }
  }
  return { repeats, kinds, verdicts, rules, lost };
}

/**
 * The offer of "Diesen und alle folgenden" (3.9d), from each copy's kind and
 * zone verdict as read before it (`FutureCopiesAsked`); `after` is the tail
 * after its save.
 *
 * Every copy with an occurrence from the cut is a target, also where no
 * field reaches it: it is cut there all the same, so it joins the tail's
 * group (3.8c). A copy with no occurrence from the cut (K11), or whose rule
 * cannot move with its tail's new date (decision 193), is named once and
 * never written. A copy without a kind or a verdict, or that cannot be read
 * there, is a target: the carry reads it again and reports it. A copy that
 * does not get the zones is named with its reason (146a): a series that
 * would turn timed on them keeps its times (K12), and so does one that does
 * not take a zone picked for the tail (`zoneMoved`, K8: its occurrences stay
 * where they are); any other gets the other changes. One of the other kind
 * is named once (K4, K13), and a single turning timed on a new event's zone
 * with that zone (K12). Where a picked zone moves a copy's occurrences to
 * other days, the offer says by how many (`days`, as for a whole series).
 * Never silent: a copy is cut even where it would get nothing else.
 */
export function futureOffer(
  plan: CarryPlan,
  asked: Pick<FutureCopiesAsked, 'kinds' | 'verdicts' | 'rules' | 'lost'>,
  after: Pick<CarryableFields, 'all_day' | 'zone'>,
  zoneMoved: boolean,
): ZoneOffer {
  const timed = turnsTimed(plan.changed, after);
  // A series that does not take the zones keeps its times: where it would
  // turn timed on them (K12), or where a zone picked for the tail moved it
  // (it gets the texts only, 146a).
  const timesStay = timed || zoneMoved;
  const days = new Map<number, number>();
  const targets: CarryTarget[] = [];
  const refused: ZoneOffer['refused'] = [];
  const notASeries: CarryTarget[] = [];
  const aSeries: CarryTarget[] = [];
  const onDefault: ZoneOffer['onDefault'] = [];
  const noOccurrence: CarryTarget[] = [];
  const ruleCannotMove: ZoneOffer['ruleCannotMove'] = [];
  const changedLost: ZoneOffer['changedLost'] = [];
  for (const target of plan.targets) {
    const key = carryTargetKey(target);
    const kind = asked.kinds[key];
    if (kind === 'no_occurrence') {
      noOccurrence.push(target);
      continue;
    }
    if (kind === 'rule_cannot_move') {
      ruleCannotMove.push({ target, rule: asked.rules[key] ?? 'unreadable' });
      continue;
    }
    targets.push(target);
    const count = asked.lost[key];
    if (count !== undefined) changedLost.push({ target, count });
    const verdict = asked.verdicts[key];
    if (kind === undefined || kind === 'unreadable' || verdict === undefined) continue;
    if (verdict.outcome === 'onDefault' && !onDefaultOnItsClock(verdict, after.zone)) {
      onDefault.push({ target, verdict });
    }
    if (verdict.outcome === 'changed' && 'zoneDays' in verdict && verdict.zoneDays !== 0) {
      days.set(verdict.zoneDays, (days.get(verdict.zoneDays) ?? 0) + 1);
    }
    if (verdict.outcome === 'refused') {
      const apart =
        timed ? null
        : verdict.reason === 'not_a_series' ? notASeries
        : verdict.reason === 'a_series' ? aSeries
        : null;
      if (apart) apart.push(target);
      // A series that would turn timed stays all-day (K12), and one a picked
      // zone does not reach keeps its times (146a); a single gets its times
      // all the same (3.8c).
      else refused.push({ target, verdict, timesStay: timesStay && kind !== 'single' });
    }
  }
  return {
    from: 'future',
    targets,
    refused,
    timesStay,
    notASeries,
    aSeries,
    onDefault,
    days: [...days].sort(([a], [b]) => a - b).map(([moved, count]) => ({ days: moved, count })),
    noOccurrence,
    ruleCannotMove,
    changedLost,
    nothingToCarry: targets.length === 0,
    silent: false,
  };
}

/** The zones a whole-series save moved the series onto (stage 13, E7): its
 *  start's and its end's, as saved; `null` without a zone move. */
export function zonesMovedTo(move: ZoneMove | null): CarriedZone | null {
  return move ? { tzid: move.anchorAfter.tzid, end_tzid: move.anchorAfter.endTzid } : null;
}

/** The key a copy's verdict is kept under, for `zoneOffer`. */
export function carryTargetKey(target: { calendar_id: string; event_id: string }): string {
  return JSON.stringify([target.calendar_id, target.event_id]);
}

const TEXT_FIELDS: readonly CarryField[] = ['title', 'location', 'description'];

/** The changed fields that go to a copy whatever its zone does (146a):
 *  title, location and description, in the plan's order. */
export function textFields(changed: readonly CarryField[]): CarryField[] {
  return changed.filter((field) => TEXT_FIELDS.includes(field));
}

/** What the offer says and does, from the plan and each copy's verdict:
 *  after a zone change, for the changed event's own zones (3.9a), or for
 *  "Nur diesen Termin" (3.9b) and "Diesen und alle folgenden" (3.9d). */
export interface ZoneOffer {
  /** Whose verdicts it was made from: a series' zone moved and each copy
   *  was asked of `zone_carry` (`series`, stage 13), each copy was asked
   *  how it takes the changed event's zones (`copies`, 3.9a:
   *  `copyZonesVerdict`), what "Nur diesen Termin" does to each copy and
   *  how its occurrence takes the zones (`occurrences`, 3.9b and 3.9c:
   *  `occurrenceCarryFor`), or what "Diesen und alle folgenden" does to
   *  each copy from its cut (`future`, 3.9d: `futureCarryFor`). */
  from: 'series' | 'copies' | 'occurrences' | 'future';
  /** The copies the carry goes to: every writable copy but those it would
   *  write nothing to — one already standing as the series does
   *  (`unchanged`) or that is no series there, with no text field changed,
   *  or, for "Nur diesen Termin", one with no occurrence there
   *  (`noOccurrence`, K11). A refused series stays: it gets the text
   *  fields, or its reason is reported. For "Diesen und alle folgenden"
   *  every copy with an occurrence from the cut whose rule can move: it is
   *  cut there all the same (3.9d). */
  targets: CarryTarget[];
  /** The copies that do not get the zone, with their verdict (146a), and,
   *  where it is this copy's own, whether it keeps its times as well (a
   *  series' tail that would turn timed does, a single does not, 3.9d);
   *  else `timesStay` says it for every copy. */
  refused: { target: CarryTarget; verdict: ZoneRefusedFor; timesStay?: boolean }[];
  /** Whether a refused copy keeps its times as well: always where a
   *  series' zone moved (its times are the verdict's), and where the
   *  changed event got times of day, which a copy that does not get its
   *  zones does not get either (K12). Otherwise it gets every other change,
   *  as every copy's occurrence does for "Nur diesen Termin". */
  timesStay: boolean;
  /** The writable copies that are no series there: the zone does not apply
   *  to them, and the offer says so once. Those that get another change are
   *  targets too: a text field where a series' zone moved (146a), any other
   *  field where each copy was asked (`copies`). */
  notASeries: CarryTarget[];
  /** The writable copies that are a series where the changed event is a
   *  single (K4): the zone does not apply to them, and the offer says so
   *  once. Those with another change are targets too. */
  aSeries: CarryTarget[];
  /** The singles that get times of day with the changed event but not its
   *  zones: written on the zone a new event takes in their calendar (K12),
   *  named with it. */
  onDefault: { target: CarryTarget; verdict: CopyZonesOnDefault }[];
  /** How far the written copies' occurrences move for the zone, in days,
   *  grouped, earliest first: one sentence each (negative is earlier, "vor",
   *  138a). Copies whose days stay are left out. */
  days: { days: number; count: number }[];
  /** The copies with no occurrence that stands for the changed one (K11),
   *  or none from the cut on for "Diesen und alle folgenden" (3.9d):
   *  nothing is written to them, and the offer names them once. */
  noOccurrence: CarryTarget[];
  /** For "Diesen und alle folgenden", the copies whose rule cannot move
   *  with their tail's new date, with why (decision 193, 3.9d): nothing is
   *  written to them, and the offer names them once. */
  ruleCannotMove: { target: CarryTarget; rule: ShiftRefusal }[];
  /** For "Diesen und alle folgenden", the copies in which occurrences changed on their own
   *  cannot go along with the new part, and how many: they are targets all the same. */
  changedLost: { target: CarryTarget; count: number }[];
  /** No copy would be written: the offer can only close. */
  nothingToCarry: boolean;
  /** Nothing to say at all: every copy already stands as the series does
   *  (or on the changed event's zones, `copies` and `occurrences`), nothing
   *  else it would get changed, no copy was skipped, and for
   *  `occurrences` every copy has an occurrence there (K11). No dialog
   *  opens. Never for `future`: each copy is cut all the same. */
  silent: boolean;
}

/**
 * The offer after a series' zone change (stage 13), for both surfaces: from
 * the plan and the verdict of each writable copy, keyed by `carryTargetKey`.
 * A copy without a verdict (its read failed) counts as a target that would
 * be written; the carry asks again once it has read it.
 *
 * A copy that is no series there gets its title, location and description
 * (146a), never the series' start or end: those are instants of the series,
 * and a single event elsewhere would land on the series' first day, or end
 * before it starts. Without a changed text field it gets nothing: it is named
 * in `notASeries` only, never in `targets`, and counts as not written, so a
 * zone-only save with a single-event copy offers no carry and writes nothing.
 */
export function zoneOffer(plan: CarryPlan, verdicts: ReadonlyMap<string, ZoneCarry>): ZoneOffer {
  const texts = textFields(plan.changed).length > 0;
  const targets: CarryTarget[] = [];
  const refused: ZoneOffer['refused'] = [];
  const notASeries: CarryTarget[] = [];
  const days = new Map<number, number>();
  let written = 0;
  let everyUnchanged = true;
  for (const target of plan.targets) {
    const verdict = verdicts.get(carryTargetKey(target));
    if (verdict === undefined) {
      everyUnchanged = false;
      targets.push(target);
      written += 1;
      continue;
    }
    switch (verdict.outcome) {
      case 'unchanged':
        if (texts) {
          targets.push(target);
          written += 1;
        }
        break;
      case 'changed':
        everyUnchanged = false;
        targets.push(target);
        written += 1;
        if (verdict.zoneDays !== 0) days.set(verdict.zoneDays, (days.get(verdict.zoneDays) ?? 0) + 1);
        break;
      case 'refused':
        everyUnchanged = false;
        if (verdict.reason === 'not_a_series') {
          notASeries.push(target);
          if (texts) {
            targets.push(target);
            written += 1;
          }
        } else {
          refused.push({ target, verdict: verdict as ZoneSeriesRefused });
          targets.push(target);
          if (texts) written += 1;
        }
        break;
    }
  }
  return {
    from: 'series',
    targets,
    refused,
    timesStay: true,
    notASeries,
    aSeries: [],
    onDefault: [],
    days: [...days].sort(([a], [b]) => a - b).map(([moved, count]) => ({ days: moved, count })),
    noOccurrence: [],
    ruleCannotMove: [],
    changedLost: [],
    nothingToCarry: written === 0,
    silent: everyUnchanged && !texts && plan.skipped.length === 0,
  };
}

// ─── A whole copy's zones where no series' start zone moved (3.9a) ────────
//
// DESIGN-event-time-zone.md, stage 3: E12, E7, T10, K4, K12. A single's
// zones, a series' end changed alone, and an event that got times of day go
// to each copy as its own editor would take a pick of them
// (`zonesOntoCopy`); a series' start zone stays `zone_carry`'s, above.

/** A copy's refusal of the zones, as the offer names it with its reason. */
export type ZoneRefusedFor = { reason: ZoneCarryRefusal; rule?: ZoneCarryRefused['rule'] };

/** A single that gets times of day with the changed event, on a new
 *  event's zone instead of the changed event's (K12). */
export type CopyZonesOnDefault = Extract<CopyZones, { outcome: 'onDefault' }>;

/**
 * The zones of a timed event as the carry carries them
 * (`CarryableFields`'s `zone`): the names it stores at each edge, as stored.
 * An end on the start's zone is stored with it (the readers give a provider's
 * blank end the start's, `read_edge_zones`); an end without one beside a
 * start with one is a clock of its own (the device's for a single, E10; UTC
 * for a series), as a stage 13 carry reads it (`zonesMovedTo`). None for an
 * all-day event (46a), and none where its calendar stores no zones (K7):
 * there the event has no zone because its calendar keeps none, which is no
 * choice of the user's, and the copies take their times as before (as a
 * tail without a zone carries, 137a).
 */
export function carriedZoneOf(
  row: { all_day: boolean; tzid?: string | null; end_tzid?: string | null },
  calendar?: { time_zones?: unknown } | null,
): CarriedZone | undefined {
  if (row.all_day || calendar?.time_zones === 'none') return undefined;
  return { tzid: row.tzid ?? null, end_tzid: row.end_tzid ?? null };
}

/** The clock a stored name names, as the core reads it (`named_clock`):
 *  `null` for none, every UTC name and a name tzdata does not know; an
 *  alias is its zone. */
function clockOf(zone: string | null): string | null {
  const named = seriesClockZone(zone);
  return named === null ? null : canonicalZone(named);
}

/**
 * The changed event's zones as the carry measures them around its save
 * (3.9a), from its zones before (`before`) and as saved (`after`). A single
 * without a zone at an edge stands on the device's clock (E10): no name, a
 * UTC name or a name tzdata does not know, as the core reads them
 * (`named_clock`). Where it became a series in this save, the save gave
 * such an edge its default (`defaultZone`, H2, 117a): the device's zone, the
 * clock it stood on already, or none where its calendar cannot store that
 * zone (22a) or its zones are only read (H4). Either is no change of the
 * user's, so that edge is measured as it stood and no copy is asked of it.
 * Another clock picked there, UTC's among them (review round 3), is
 * measured from the device's, by its name, and travels.
 */
export function zonesAroundSave(input: {
  before: CarriedZone | undefined;
  after: CarriedZone | undefined;
  becameSeries: boolean;
  /** The device's zone as the save read it (`deviceZoneName`). */
  deviceZone: string | null;
  /** The zone the save gave an edge without one: the device's where its
   *  calendar takes it (`deviceDefaultZone`), else none (review round 4). */
  defaultZone: string | null;
}): { before: CarriedZone | undefined; after: CarriedZone | undefined } {
  const { before, after, becameSeries, deviceZone, defaultZone } = input;
  if (!becameSeries || before === undefined || after === undefined || clockOf(deviceZone) === null) {
    return { before, after };
  }
  const given = clockOf(defaultZone);
  // One edge as measured, before and after.
  const edge = (was: string | null, now: string | null): [string | null, string | null] => {
    if (clockOf(was) !== null) return [was, now];
    return clockOf(now) === given ? [was, was] : [deviceZone, now];
  };
  const [tzidWas, tzid] = edge(before.tzid, after.tzid);
  const [endWas, end] = edge(before.end_tzid, after.end_tzid);
  return { before: { tzid: tzidWas, end_tzid: endWas }, after: { tzid, end_tzid: end } };
}

/** A single that turned timed on a new event's zone that is the changed
 *  event's clock at both edges (`to`): it got the zones after all, and is
 *  not named (K12). One without a zone stands on each device's clock, never
 *  the changed event's. */
function onDefaultOnItsClock(verdict: CopyZonesOnDefault, to: CarriedZone | null | undefined): boolean {
  return (
    to != null &&
    verdict.tzid !== null &&
    verdict.end_tzid !== null &&
    clockOf(verdict.tzid) === clockOf(to.tzid) &&
    clockOf(verdict.end_tzid) === clockOf(to.end_tzid)
  );
}

/** How each whole copy is asked of the changed event's zones where no
 *  series' start zone moved (`copyZonesVerdict`), as the editor hands it
 *  over. */
export interface CopyZonesQuestion {
  /** The changed event is a series after its save (K4). */
  repeats: boolean;
  /** It became a series in this save: it was a single before. */
  becameSeries: boolean;
}

/** Whether the edit gave the changed event times of day (T10). */
function turnsTimed(changed: readonly CarryField[], after: Pick<CarryableFields, 'all_day'>): boolean {
  return changed.includes('all_day') && !after.all_day;
}

/**
 * What one whole copy, as just read, gets of the changed event's zones
 * where no series' start zone moved (3.9a): the core's verdict
 * (`zonesOntoCopy`) on the copy and its calendar. The offer asks it of
 * every copy before it opens, the carry again of the copy it is about to
 * write, so both name the same reason. `device` is this device, built once
 * per pass, for a single turning timed (K12).
 *
 * An event that became a series in this save had no series whose start
 * zone `zone_carry` could carry, and the core leaves a series copy's start
 * zone to it (`unchanged`): the zone was changed on a single, so the series
 * copy is named as K4 names one (`a_series`).
 */
export function copyZonesVerdict(
  question: CopyZonesQuestion,
  copy: CopyRow & { zones_read_only?: boolean },
  after: CarryableFields,
  changed: readonly CarryField[],
  calendar: Parameters<typeof calendarZoneFacts>[0],
  device: EventZoneDevice,
): CopyZones {
  const verdict = zonesOntoCopy(
    { after: after.zone ?? null, changed, repeats: question.repeats },
    copy,
    calendar,
    null,
    device,
  );
  if (
    verdict.outcome === 'unchanged' &&
    question.becameSeries &&
    copy.recurrence?.rrule &&
    changed.includes('start_zone') &&
    !turnsTimed(changed, after)
  ) {
    return { outcome: 'refused', reason: 'a_series' };
  }
  return verdict;
}

/** The copies' verdicts where each whole copy was asked of the changed
 *  event's zones, with the question they were asked with, as the editor
 *  hands them to the carry (3.9a). */
export interface CopyZonesAsked {
  question: CopyZonesQuestion;
  /** Each copy's verdict as read before the offer opened, keyed by
   *  `carryTargetKey`; a copy whose read failed has none. */
  verdicts: Record<string, CopyZones>;
}

/**
 * Whether the carry asks each whole copy of the changed event's zones
 * (3.9a): for "Ganze Serie" (a single's save is one), where a zone of the
 * changed event changed (E12, E7) or it got times of day (T10), and it has
 * zones to carry. A series' start zone that moved with an answer is
 * `zone_carry`'s instead (stage 13).
 */
export function asksCopyZones(
  scope: CarryScope,
  plan: Pick<CarryPlan, 'changed'>,
  after: CarryableFields,
  zoneMove: ZoneMove | null,
): boolean {
  if (scope !== 'series' || after.zone == null) return false;
  if (zoneMove !== null && plan.changed.includes('start_zone')) return false;
  return (
    plan.changed.includes('start_zone') ||
    plan.changed.includes('end_zone') ||
    turnsTimed(plan.changed, after)
  );
}

/**
 * Each writable copy as it is now, asked how it takes the changed event's
 * zones, before the offer opens (3.9a): the offer leaves out the copies
 * already right and names the ones that do not get them (146a, K4, K12). A
 * copy whose read fails has no verdict and counts as one to write; the
 * carry reads it again. `device` is built once for the pass.
 */
export async function copyZonesBeforeOffer<C>(input: {
  plan: Pick<CarryPlan, 'changed' | 'targets'>;
  after: CarryableFields;
  question: CopyZonesQuestion;
  calendarOf: (calendarId: string) => (C & Parameters<typeof calendarZoneFacts>[0]) | undefined;
  read: (
    eventId: string,
    calendarId: string,
  ) => Promise<(CopyRow & { zones_read_only?: boolean }) | null | undefined>;
  device: EventZoneDevice;
}): Promise<Record<string, CopyZones>> {
  const { plan, after, question, calendarOf, read, device } = input;
  const verdicts: Record<string, CopyZones> = {};
  for (const target of plan.targets) {
    try {
      const copy = await read(target.event_id, target.calendar_id);
      if (copy == null) continue;
      verdicts[carryTargetKey(target)] = copyZonesVerdict(
        question,
        copy,
        after,
        plan.changed,
        calendarOf(target.calendar_id),
        device,
      );
    } catch {
      // No verdict: the carry reads this copy again.
    }
  }
  return verdicts;
}

/**
 * The offer a carry makes, for both surfaces: from each copy's `zone_carry`
 * verdict where a series' start zone moved (stage 13), from each copy's
 * `copyZonesVerdict` where the editor asked them (3.9a), from each copy's
 * kind for "Nur diesen Termin" (3.9b, `occurrenceOffer`) or for "Diesen und
 * alle folgenden" (3.9d, `futureOffer`) where the editor asked them; `null`
 * otherwise: every writable copy is offered.
 */
export function carryOfferFor(input: {
  plan: CarryPlan;
  scope: CarryScope;
  after: Pick<CarryableFields, 'all_day' | 'zone'>;
  /** A series' start zone moved with an answer (`ZoneMove`), or a tail's
   *  (3.9d-2): a copy that does not take it keeps its times. */
  zoneMoved: boolean;
  zoneVerdicts: Record<string, ZoneCarry> | null;
  copyZones: CopyZonesAsked | null;
  /** What "Nur diesen Termin" does to each copy, as read before the offer
   *  (3.9b). */
  occurrences: OccurrenceCopiesAsked | null;
  /** What "Diesen und alle folgenden" does to each copy, as read before the
   *  offer (3.9d). */
  future: FutureCopiesAsked | null;
}): ZoneOffer | null {
  const { plan, scope, after, zoneMoved, zoneVerdicts, copyZones, occurrences, future } = input;
  if (scope === 'occurrence') return occurrences ? occurrenceOffer(plan, occurrences, after) : null;
  if (scope === 'future') return future ? futureOffer(plan, future, after, zoneMoved) : null;
  if (scope !== 'series') return null;
  if (zoneMoved && zoneVerdicts && plan.changed.includes('start_zone')) {
    return zoneOffer(plan, new Map(Object.entries(zoneVerdicts)));
  }
  return copyZones ? copyZonesOffer(plan, new Map(Object.entries(copyZones.verdicts)), after) : null;
}

/**
 * The changed event's zones as the carry names them (`zonesTo` of
 * `carryOfferText`, `carryFieldNames`, `zoneRefusalText`), and whether an
 * edge without a zone is named as the device's clock (`ownClock`), for both
 * surfaces: where a series' zone moved, the zones it moved to (stage 13);
 * the changed event's own where each copy was asked of them (3.9a), of its
 * occurrence (3.9c) or of its tail (3.9d). A single's edge without a zone
 * stands on the device's clock (E10), and so does an occurrence's: it reads
 * "no zone" as a single does; so does a tail whose rule the save cleared.
 */
export function carryZonesNamed(input: {
  zoneMove: ZoneMove | null;
  copyZones: CopyZonesAsked | null;
  occurrences: OccurrenceCopiesAsked | null;
  future: FutureCopiesAsked | null;
  after: Pick<CarryableFields, 'zone'>;
}): { zonesTo: CarriedZone | null; ownClock: boolean } {
  const { zoneMove, copyZones, occurrences, future, after } = input;
  return {
    zonesTo:
      zonesMovedTo(zoneMove) ?? (copyZones || occurrences || future ? (after.zone ?? null) : null),
    ownClock:
      (copyZones !== null && !copyZones.question.repeats) ||
      occurrences !== null ||
      (future !== null && !future.repeats),
  };
}

/**
 * What a whole copy is written with where no series' start zone moved
 * (3.9a), from its verdict (`copyZonesVerdict`): the changed fields laid
 * over it (`carryOnto`), and the zones it is written with, `null` where it
 * keeps its own. It gets every other change, the zones apart (146a, K4); a
 * copy that turns timed with the changed event but does not get its zones
 * stays all-day and gets the texts only (K12): a series' occurrences would
 * move onto a clock nobody chose. A single turning timed that way is
 * mostly `onDefault` and gets its times on a new event's zone; one whose
 * zones are only read there (H4) is refused and stays all-day too. In a
 * calendar without zones a copy is `unchanged` and gets the times without
 * a zone (K7).
 */
export function copyZonesCarry(
  verdict: CopyZones,
  changed: readonly CarryField[],
  after: Pick<CarryableFields, 'all_day'>,
): { fields: CarryField[]; zones: EventZones | null } {
  const others = changed.filter((field) => field !== 'start_zone' && field !== 'end_zone');
  switch (verdict.outcome) {
    case 'changed':
    case 'onDefault':
      return { fields: others, zones: { tzid: verdict.tzid, end_tzid: verdict.end_tzid } };
    case 'unchanged':
      return { fields: others, zones: null };
    case 'refused':
      return { fields: turnsTimed(changed, after) ? textFields(changed) : others, zones: null };
  }
}

/**
 * The offer where each whole copy was asked of the changed event's zones
 * (3.9a, `copyZonesVerdict`), keyed by `carryTargetKey`; `after` is the
 * changed event after its save. A copy without a verdict (its read failed)
 * counts as a target that would be written; the carry asks again once it
 * has read it.
 *
 * A copy goes where the carry writes something (`copyZonesCarry`); a copy
 * that refuses with a reason of its calendar's stays a target either way,
 * so the carry names it, written without the zones or not changed. A copy
 * of the other kind (K4) is named once, apart, and is a target only where
 * another field changed. A single that turned timed on a new event's zone
 * is named with it (K12), unless that zone is the changed event's clock.
 * Nothing to say at all, where every copy already stands on the zones, no
 * other field changed and no copy was skipped.
 */
export function copyZonesOffer(
  plan: CarryPlan,
  verdicts: ReadonlyMap<string, CopyZones>,
  after: Pick<CarryableFields, 'all_day' | 'zone'>,
): ZoneOffer {
  const timed = turnsTimed(plan.changed, after);
  const others = plan.changed.some((field) => field !== 'start_zone' && field !== 'end_zone');
  const targets: CarryTarget[] = [];
  const refused: ZoneOffer['refused'] = [];
  const notASeries: CarryTarget[] = [];
  const aSeries: CarryTarget[] = [];
  const onDefault: ZoneOffer['onDefault'] = [];
  let written = 0;
  let everyUnchanged = true;
  for (const target of plan.targets) {
    const verdict = verdicts.get(carryTargetKey(target));
    if (verdict === undefined) {
      everyUnchanged = false;
      targets.push(target);
      written += 1;
      continue;
    }
    if (verdict.outcome !== 'unchanged') everyUnchanged = false;
    const writes = (() => {
      const carried = copyZonesCarry(verdict, plan.changed, after);
      return carried.zones !== null || carried.fields.length > 0;
    })();
    if (verdict.outcome === 'onDefault' && !onDefaultOnItsClock(verdict, after.zone)) {
      onDefault.push({ target, verdict });
    }
    if (verdict.outcome === 'refused') {
      // A copy of the other kind that gets the other changes is named
      // apart; one that turns timed keeps its times (K12) and is named with
      // its reason, as a copy whose calendar refuses is.
      const apart =
        timed ? null
        : verdict.reason === 'not_a_series' ? notASeries
        : verdict.reason === 'a_series' ? aSeries
        : null;
      if (apart) apart.push(target);
      else refused.push({ target, verdict });
      if (writes || !apart) targets.push(target);
      if (writes) written += 1;
      continue;
    }
    if (writes) {
      targets.push(target);
      written += 1;
    }
  }
  return {
    from: 'copies',
    targets,
    refused,
    timesStay: timed,
    notASeries,
    aSeries,
    onDefault,
    days: [],
    noOccurrence: [],
    ruleCannotMove: [],
    changedLost: [],
    nothingToCarry: written === 0,
    silent: everyUnchanged && !others && plan.skipped.length === 0,
  };
}

/** The changed fields that are the changed event's times: a copy that is
 *  no series where a series' zone moved does not get them (146a). */
const TIME_FIELDS: readonly CarryField[] = ['start', 'end', 'all_day'];

/**
 * What the carry question says (DESIGN-event-groups.md, Stufe 2), for both
 * surfaces: the question with how far the copies move, how many do not get
 * the zone, how many have no occurrence there and how many have a rule that
 * cannot move (`offerMessage`), and why each copy that does not get the
 * change or the zone does not (`zoneReasons`): the copies refused with their
 * reason, the singles on a new event's zone (K12), the copies of the other
 * kind (K4), then the copies with no occurrence there (K11, 3.9b) or none
 * from the cut on, and the copies whose rule cannot move with their tail's
 * new date (3.9d). `zonesTo` is the changed event's zones now, named by
 * their city; `ownClock` where the changed event is a single, one
 * occurrence or a tail whose save cleared its rule, whose edge without a
 * zone stands on the device's clock, not on UTC (`carryZonesNamed`).
 */
export function carryOfferText(input: {
  plan: CarryPlan;
  offer: ZoneOffer | null;
  zonesTo: CarriedZone | null;
  ownClock: boolean;
  calendarName: (id: string) => string;
  t: Translate;
}): { offerMessage: string; zoneReasons: string[] } {
  const { plan, offer, zonesTo, ownClock, calendarName, t } = input;
  const times = plan.changed.some((field) => TIME_FIELDS.includes(field));
  const zoneReasons = offer
    ? [
        ...offer.refused.map(({ target, verdict, timesStay }) =>
          t(
            (timesStay ?? offer.timesStay)
              ? 'dialogs.eventGroupCarry.zoneRefused'
              : 'dialogs.eventGroupCarry.zoneRefusedOthers',
            {
              calendar: calendarName(target.calendar_id),
              reason: zoneRefusalText(verdict, zonesTo, t),
            },
          ),
        ),
        ...offer.onDefault.map(({ target, verdict }) =>
          onDefaultSentence('zoneRefusedOthers', calendarName(target.calendar_id), verdict, zonesTo, t),
        ),
        // Where a series' zone moved and the save also changed its times,
        // the sentence says the copy does not get them: a single event
        // elsewhere keeps its own (146a). Where each copy was asked, it gets
        // every other change (K4).
        ...offer.notASeries.map((target) =>
          t(
            offer.from === 'series' && times
              ? 'dialogs.eventGroupCarry.zoneNotASeriesTimes'
              : 'dialogs.eventGroupCarry.zoneNotASeries',
            { calendar: calendarName(target.calendar_id) },
          ),
        ),
        ...offer.aSeries.map((target) =>
          t('dialogs.eventGroupCarry.zoneASeries', { calendar: calendarName(target.calendar_id) }),
        ),
        // For "Diesen und alle folgenden": none from the cut on (3.9d).
        ...offer.noOccurrence.map((target) =>
          t(
            offer.from === 'future'
              ? 'dialogs.eventGroupCarry.noOccurrenceFrom'
              : 'dialogs.eventGroupCarry.noOccurrence',
            { calendar: calendarName(target.calendar_id) },
          ),
        ),
        // A rule that cannot move with its tail's new date (decision 193),
        // and that the copy is left as it is for it: nothing else of the
        // change is written to it either.
        ...offer.ruleCannotMove.map(({ target, rule }) =>
          t('dialogs.eventGroupCarry.shiftRefusedStays', {
            calendar: calendarName(target.calendar_id),
            reason: t(`dialogs.moveScope.refusal.${rule}`),
          }),
        ),
        ...offer.changedLost.map(({ target, count }) =>
          t('dialogs.eventGroupCarry.changedLost', {
            calendar: calendarName(target.calendar_id),
            count,
          }),
        ),
      ]
    : [];
  const question = t('dialogs.eventGroupCarry.message', {
    count: offer ? offer.targets.length : plan.targets.length,
    // The zones by the city of the changed event's new zones, first (143a, E7).
    fields: carryFieldNames(plan.changed, zonesTo, t, ownClock).join(', '),
  });
  if (!offer) return { offerMessage: question, zoneReasons };
  const days = offer.days.map(({ days: moved, count }) =>
    t(
      moved < 0
        ? 'dialogs.eventGroupCarry.zoneDaysEarlier'
        : 'dialogs.eventGroupCarry.zoneDaysLater',
      {
        count,
        days: t('dialogs.eventGroupCarry.dayCount', { count: Math.abs(moved) }),
      },
    ),
  );
  // A skipped copy does not get the zone either, where there is one to get:
  // "Nur diesen Termin" and "Diesen und alle folgenden" name it as skipped
  // only where no zone changed and the changed event did not get times of
  // day on one (T10).
  const zoneAsked =
    offer.from === 'series' ||
    offer.from === 'copies' ||
    plan.changed.includes('start_zone') ||
    plan.changed.includes('end_zone') ||
    (plan.changed.includes('all_day') && zonesTo !== null);
  const refusedCount =
    offer.refused.length + offer.onDefault.length + (zoneAsked ? plan.skipped.length : 0);
  const refused =
    refusedCount > 0
      ? [t('dialogs.eventGroupCarry.zoneRefusedCount', { count: refusedCount })]
      : [];
  const none =
    offer.noOccurrence.length > 0
      ? [
          t(
            offer.from === 'future'
              ? 'dialogs.eventGroupCarry.noOccurrenceFromCount'
              : 'dialogs.eventGroupCarry.noOccurrenceCount',
            { count: offer.noOccurrence.length },
          ),
        ]
      : [];
  const stuck =
    offer.ruleCannotMove.length > 0
      ? [t('dialogs.eventGroupCarry.shiftRefusedCount', { count: offer.ruleCannotMove.length })]
      : [];
  const lost =
    offer.changedLost.length > 0
      ? [t('dialogs.eventGroupCarry.changedLostCount', { count: offer.changedLost.length })]
      : [];
  return {
    offerMessage: [question, ...days, ...refused, ...none, ...stuck, ...lost].join(' '),
    zoneReasons,
  };
}

/** "…bekommt die Zeitzone nicht: …" (`key`), and the zone a single turning
 *  timed takes instead, a new event's in its calendar (K12). */
function onDefaultSentence(
  key: 'zoneRefusedOthers' | 'changedWithoutZone',
  calendar: string,
  verdict: CopyZonesOnDefault,
  zonesTo: CarriedZone | null,
  t: Translate,
): string {
  const first = t(`dialogs.eventGroupCarry.${key}`, {
    calendar,
    reason: zoneRefusalText(verdict, zonesTo, t),
  });
  const second =
    verdict.tzid === null
      ? t('dialogs.eventGroupCarry.onDefaultNone')
      : t('dialogs.eventGroupCarry.onDefaultZone', { zone: zoneCityName(verdict.tzid) });
  return `${first} ${second}`;
}

/**
 * What the carry's report says of a whole copy asked of the changed
 * event's zones (3.9a), or of a copy's occurrence (3.9c), `null` where it
 * says nothing: written without the
 * zones or not changed, with the reason (146a), and a single on a new
 * event's zone with that zone (K12), unless that zone is the changed
 * event's clock (`zonesTo`). A copy of the other kind that gets the other
 * changes (K4) is said where the offer did not name it already: `offered`
 * is the verdict the offer was made from, none where the copy's read
 * failed then. A single the offer put on a new event's zone is said with
 * it also where a retry finds the copy as read for this write (`copy`) on
 * that zone already (review rounds 2 and 3).
 */
export function copyZonesReport(input: {
  verdict: CopyZones;
  offered?: CopyZones | null;
  /** The copy's zones as read for this write. */
  copy: { tzid?: string | null; end_tzid?: string | null } | null;
  written: boolean;
  calendar: string;
  changed: readonly CarryField[];
  after: Pick<CarryableFields, 'all_day'>;
  zonesTo: CarriedZone | null;
  t: Translate;
}): string | null {
  const { offered, copy, written, calendar, changed, after, zonesTo, t } = input;
  // A single the offer put on a new event's zone that stands there already
  // when it is written: an earlier pass wrote it, its answer lost, and this
  // one writes the rest again. It still stands on that zone (K12). One that
  // came to times of day on another zone meanwhile keeps that one, unsaid.
  const verdict =
    input.verdict.outcome === 'unchanged' &&
    offered?.outcome === 'onDefault' &&
    written &&
    copy != null &&
    clockOf(copy.tzid ?? null) === clockOf(offered.tzid) &&
    clockOf(copy.end_tzid ?? null) === clockOf(offered.end_tzid)
      ? offered
      : input.verdict;
  if (verdict.outcome === 'onDefault') {
    return onDefaultOnItsClock(verdict, zonesTo)
      ? null
      : onDefaultSentence('changedWithoutZone', calendar, verdict, zonesTo, t);
  }
  if (verdict.outcome !== 'refused') return null;
  const apart =
    (verdict.reason === 'not_a_series' || verdict.reason === 'a_series') &&
    !turnsTimed(changed, after);
  if (apart && offered?.outcome === 'refused' && offered.reason === verdict.reason) return null;
  return t(
    written ? 'dialogs.eventGroupCarry.changedWithoutZone' : 'dialogs.eventGroupCarry.notChangedReason',
    { calendar, reason: zoneRefusalText(verdict, zonesTo, t) },
  );
}

type Translate = (key: string, values?: Record<string, unknown>) => string;

/**
 * The changed fields as the carry question names them, in the plan's order
 * (143a, E12): the zones by the city of the zone each edge has now (`to`),
 * "Zeitzone: New York" where both edges changed onto one city, else
 * "Zeitzone Beginn: …" and "Zeitzone Ende: …" (E7); every other field by its
 * name. `ownClock` where the changed event is a single or one occurrence:
 * an edge without a zone stands on the device's clock there, "keine
 * eigene", not on UTC (E10).
 */
export function carryFieldNames(
  changed: readonly CarryField[],
  to: CarriedZone | null,
  t: Translate,
  ownClock = false,
): string[] {
  const named = (zone: string | null) =>
    ownClock && zone === null ? t('dialogs.eventGroupCarry.zoneNone') : zoneCityName(zone);
  const start = named(to?.tzid ?? null);
  const end = named(to?.end_tzid ?? null);
  const together = changed.includes('start_zone') && changed.includes('end_zone') && start === end;
  return changed.flatMap((field) => {
    if (field === 'start_zone') {
      return [
        together
          ? t('dialogs.eventGroupCarry.field.zone', { zone: start })
          : t('dialogs.eventGroupCarry.field.start_zone', { zone: start }),
      ];
    }
    if (field === 'end_zone') {
      return together ? [] : [t('dialogs.eventGroupCarry.field.end_zone', { zone: end })];
    }
    return [t(`dialogs.eventGroupCarry.field.${field}`)];
  });
}

/**
 * Why a copy does not get the zone, as the clause the offer and the report
 * put after "bekommt die Zeitzone nicht:". `to` is the changed event's zones
 * now, named by their city: the start's, the end's where the end's zone is
 * the one the calendar cannot store. A rule that cannot move says the rule's
 * own reason, as the zone question does (`dialogs.moveScope.refusal.*`).
 */
export function zoneRefusalText(verdict: ZoneRefusedFor, to: CarriedZone | null, t: Translate): string {
  const city = zoneCityName(
    verdict.reason === 'end_zone_not_storable' ? (to?.end_tzid ?? null) : (to?.tzid ?? null),
  );
  if (verdict.reason === 'rule_cannot_move') {
    return t(`dialogs.moveScope.refusal.${verdict.rule ?? 'unreadable'}`, { clock: city });
  }
  return t(`dialogs.eventGroupCarry.zoneRefusal.${verdict.reason}`, { zone: city });
}
