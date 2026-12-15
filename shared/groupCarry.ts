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
import { endsByDateOf, seriesZoneOf, type RecurringEventLike } from './recurrence';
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
 * `series` updates each copy's row. `occurrence` does to each copy what the
 * edit did to the anchor: EXDATE the series at that instant and put a
 * standalone event in its place. `future` splits each copy's own series at the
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
 * its series or carved out in its place (`occurrenceCarryFor`, K9; the carry
 * dialogs until 3.9 carve out every copy).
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
 * reporting the one copy; both callers already keep a list of members they
 * could not write.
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
  | { kind: 'in-place'; id: string; slot: string; row: T; zones: EventZones; verdict: CopyZones }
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
    // this edit (an earlier carry moved it there).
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
type CopyCalendar = Parameters<typeof calendarZonesOf>[0] &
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
 *   old one short by `plan` (`writeSeriesSplit`).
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
  | { kind: 'split'; cut: string; plan: SeriesCutPlan; row: T; verdict: FutureZoneVerdict }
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
  rows: readonly RecurringEventLike[];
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
  const shaped = (
    row: T,
    series: TailSeries,
    verdict: FutureZoneVerdict,
    shiftMinutes = 0,
  ): FutureCarry<T> => {
    const written = { ...row, ...series };
    return plan.kind === 'whole'
      ? { kind: 'whole', cut, row: written, shiftMinutes, verdict }
      : { kind: 'split', cut, plan, row: written, verdict };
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

/** What the offer after a zone change says and does, from the plan and each
 *  copy's verdict. */
export interface ZoneOffer {
  /** The copies the carry goes to: every writable copy but those it would
   *  write nothing to — one already standing as the series does
   *  (`unchanged`) or that is no series there, with no text field changed.
   *  A refused series stays: it gets the text fields, or its reason is
   *  reported. */
  targets: CarryTarget[];
  /** The series that do not get the zone, with their verdict (146a). */
  refused: { target: CarryTarget; verdict: ZoneSeriesRefused }[];
  /** The writable copies that are no series there: the zone does not apply
   *  to them, and the offer says so once. Those with a changed text field
   *  are targets too. */
  notASeries: CarryTarget[];
  /** How far the written copies' occurrences move for the zone, in days,
   *  grouped, earliest first: one sentence each (negative is earlier, "vor",
   *  138a). Copies whose days stay are left out. */
  days: { days: number; count: number }[];
  /** No copy would be written: the offer can only close. */
  nothingToCarry: boolean;
  /** Nothing to say at all: every copy already stands as the series does,
   *  no text field changed, and no copy was skipped. No dialog opens. */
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
    targets,
    refused,
    notASeries,
    days: [...days].sort(([a], [b]) => a - b).map(([moved, count]) => ({ days: moved, count })),
    nothingToCarry: written === 0,
    silent: everyUnchanged && !texts && plan.skipped.length === 0,
  };
}

type Translate = (key: string, values?: Record<string, unknown>) => string;

/**
 * The changed fields as the carry question names them, in the plan's order
 * (143a, E12): the zones by the city of the zone each edge has now (`to`),
 * "Zeitzone: New York" where both edges changed onto one city, else
 * "Zeitzone Beginn: …" and "Zeitzone Ende: …" (E7); every other field by its
 * name.
 */
export function carryFieldNames(
  changed: readonly CarryField[],
  to: CarriedZone | null,
  t: Translate,
): string[] {
  const start = zoneCityName(to?.tzid ?? null);
  const end = zoneCityName(to?.end_tzid ?? null);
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
export function zoneRefusalText(verdict: ZoneSeriesRefused, to: CarriedZone | null, t: Translate): string {
  const city = zoneCityName(
    verdict.reason === 'end_zone_not_storable' ? (to?.end_tzid ?? null) : (to?.tzid ?? null),
  );
  if (verdict.reason === 'rule_cannot_move') {
    return t(`dialogs.moveScope.refusal.${verdict.rule ?? 'unreadable'}`, { clock: city });
  }
  return t(`dialogs.eventGroupCarry.zoneRefusal.${verdict.reason}`, { zone: city });
}
