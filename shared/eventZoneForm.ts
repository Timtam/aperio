// The zone part of an event's form — this surface's door into
// `cal_core::event_zone_form` (DESIGN-event-time-zone.md, Stufe 2).
//
// Every rule is the core's (H7): how an editor's two edges open and link
// (E9), what each shows and which clock its fields stand on, what a save
// writes and why it is refused, the device's default (E1, 117a), what a pick
// and a switch do, and the series' clock change a save settles first (H8 to
// H10). This module builds the questions from what an editor holds, sends
// them through the door, and sequences what the shell does with the answers:
// it moves the fields, asks the weekday question (`seriesClockChange`, 138a)
// and applies its answer. It decides nothing the core answers.

import {
  clocksOf,
  DEVICE_CLOCK,
  fieldInstant,
  keepingInstants,
  onEdgeClocks,
  keepingWallTimes,
  type ClockFields,
  type EdgeClocks,
  type FieldInstant,
} from './clockFields';
import type { CarriedZone } from './generated/CarriedZone';
import type { CarryField } from './generated/CarryField';
import type { CopyOccurrence } from './generated/CopyOccurrence';
import type { CopyZones } from './generated/CopyZones';
import type { DeviceDefault } from './generated/DeviceDefault';
import type { EdgeMoves } from './generated/EdgeMoves';
import type { EdgePick } from './generated/EdgePick';
import type { EdgeView } from './generated/EdgeView';
import type { EventZoneCalendar } from './generated/EventZoneCalendar';
import type { EventZoneDevice } from './generated/EventZoneDevice';
import type { EventZoneEditor } from './generated/EventZoneEditor';
import type { EventZoneForm } from './generated/EventZoneForm';
import type { EventZoneInstants } from './generated/EventZoneInstants';
import type { EventZoneOpened } from './generated/EventZoneOpened';
import type { EventZoneQuestion } from './generated/EventZoneQuestion';
import type { EventZoneSituation } from './generated/EventZoneSituation';
import type { EventZoneState } from './generated/EventZoneState';
import type { EventZoneView } from './generated/EventZoneView';
import type { ReadOnlyReason } from './generated/ReadOnlyReason';
import type { SavedZones } from './generated/SavedZones';
import type { SlotMoveQuestion } from './generated/SlotMoveQuestion';
import type { ZoneAsk } from './generated/ZoneAsk';
import type { ZoneChanges } from './generated/ZoneChanges';
import type { ZoneChosen } from './generated/ZoneChosen';
import type { ZoneEdge } from './generated/ZoneEdge';
import type { ZoneSaveRefusal } from './generated/ZoneSaveRefusal';
import type { ZoneSwitched } from './generated/ZoneSwitched';
import type { ZoneWait } from './generated/ZoneWait';
import {
  deviceZoneName,
  ruleWithoutUntil,
  untilTextOf,
  unusableZones,
  withTypedEnd,
  zoneUsableHere,
} from './recurrence';
import {
  movedSlots,
  seriesClockChange,
  seriesClockZone,
  type ClockChangeAnswer,
  type ClockChangeRefusal,
  type SeriesClockChange,
} from './seriesClock';
import type { RuleSetAt } from './ruleSetAt';
import { applyClockChange, type ClockChangeApplied, type ZoneAnswer } from './seriesZoneForm';
import { listedZoneLabels } from './zoneList';

export type { DeviceDefault } from './generated/DeviceDefault';
export type { EdgeClock } from './generated/EdgeClock';
export type { EdgeMove } from './generated/EdgeMove';
export type { EdgeMoves } from './generated/EdgeMoves';
export type { EdgePick } from './generated/EdgePick';
export type { EdgePlacement } from './generated/EdgePlacement';
export type { EdgeState } from './generated/EdgeState';
export type { EdgeView } from './generated/EdgeView';
export type { EditScope } from './generated/EditScope';
export type { EventZoneCalendar } from './generated/EventZoneCalendar';
export type { EventZoneDevice } from './generated/EventZoneDevice';
export type { EventZoneEditor } from './generated/EventZoneEditor';
export type { EventZoneForm } from './generated/EventZoneForm';
export type { EventZoneInstants } from './generated/EventZoneInstants';
export type { EventZoneNow } from './generated/EventZoneNow';
export type { EventZoneOpened } from './generated/EventZoneOpened';
export type { EventZoneSituation } from './generated/EventZoneSituation';
export type { EventZoneState } from './generated/EventZoneState';
export type { EventZoneView } from './generated/EventZoneView';
export type { KeepMode } from './generated/KeepMode';
export type { PickedZone } from './generated/PickedZone';
export type { ReadOnlyReason } from './generated/ReadOnlyReason';
export type { RepeatClock } from './generated/RepeatClock';
export type { CopyOccurrence } from './generated/CopyOccurrence';
export type { CopyZones } from './generated/CopyZones';
export type { SavedZones } from './generated/SavedZones';
export type { ZoneAsk } from './generated/ZoneAsk';
export type { ZoneChanges } from './generated/ZoneChanges';
export type { ZoneChosen } from './generated/ZoneChosen';
export type { ZoneClockChange } from './generated/ZoneClockChange';
export type { ZoneEdge } from './generated/ZoneEdge';
export type { ZoneFormKind } from './generated/ZoneFormKind';
export type { ZoneSaveRefusal } from './generated/ZoneSaveRefusal';
export type { ZoneSwitched } from './generated/ZoneSwitched';
export type { ZoneWait } from './generated/ZoneWait';

/** This surface's door into `cal_core::event_zone_form`. */
export interface EventZoneFormRules {
  /** One question as JSON in, the answer as JSON out; JSON `null` where an
   *  instant is not RFC 3339, or a pick does not go through. */
  eventZoneFormJson(questionJson: string): string;
}

let installedRules: EventZoneFormRules | null = null;

/** Bind this surface's door into the core. */
export function installEventZoneFormRules(rules: EventZoneFormRules): void {
  installedRules = rules;
}

function rules(): EventZoneFormRules {
  if (installedRules === null) {
    // Loud, not a local fallback: a copy of the rules here is the copy the
    // core exists to replace (H7).
    throw new Error(
      'event zone form rules used before installEventZoneFormRules() — the surface ' +
        'must bind its door into cal_core::event_zone_form at startup',
    );
  }
  return installedRules;
}

function ask<T>(question: EventZoneQuestion): T | null {
  return JSON.parse(rules().eventZoneFormJson(JSON.stringify(question))) as T | null;
}

/** An answer the core always gives; none is a door out of step with it. */
function given<T>(answer: T | null, op: string): T {
  if (answer === null) throw new Error(`the core gave no answer to "${op}", which it always answers`);
  return answer;
}

// --- the questions, one per op (the answers carry no op) ---

/** How an editor's two edges open (E9): linked where both are one clock. */
export function openEventZones(opened: EventZoneOpened | null): EventZoneState {
  return given(ask<EventZoneState>({ op: 'open', opened }), 'open');
}

/** What the form shows of each edge, and what the calendar says about it.
 *  `null` where an instant is not RFC 3339. */
export function eventZoneView(form: EventZoneForm): EventZoneView | null {
  return ask<EventZoneView>({ op: 'view', form });
}

/** The zones a save writes, why it is refused, and the series' clock change
 *  it settles first (H8). `null` where an instant is not RFC 3339. */
export function eventZonesToSave(form: EventZoneForm, changed: ZoneChanges): SavedZones | null {
  return ask<SavedZones>({ op: 'save', form, changed });
}

/** The zone a new event with a time of day gets (E1), or why it gets none
 *  (22a). */
export function deviceDefaultZone(calendar: EventZoneCalendar | null, device: EventZoneDevice): DeviceDefault {
  return given(ask<DeviceDefault>({ op: 'deviceDefault', calendar, device }), 'deviceDefault');
}

/**
 * The zones a new event with a time of day gets where no editor asks the core
 * (E1, DESIGN-event-time-zone.md, 3.1): quick add on both devices (Magic Tap
 * and "+ new event" on the phone land there) and Siri. The core's default for
 * this device and `calendar`, the same zone at both edges; none where it gives
 * none (a device on UTC or on a name tzdata does not know, 26a; a calendar
 * without zones or without this one, T10), and never a question. `calendar`
 * is `null` where its row is not known: the core then reads every default.
 * `deviceZone` is the device's zone when the event was asked for, as the
 * runtime names it (Siri records it); the runtime's now where absent.
 */
export function newEventZones(
  calendar: Parameters<typeof calendarZoneFacts>[0],
  deviceZone: string | null = deviceZoneName(),
): { tzid: string | null; end_tzid: string | null } {
  const zone = deviceDefaultZone(calendarZoneFacts(calendar), deviceZoneFacts(deviceZone, [])).zone;
  return { tzid: zone, end_tzid: zone };
}

/**
 * What a quick add's typed date and time name for a new event with the zone
 * `tzid` (`newEventZones`), read as the editor reads a single's start: on that
 * zone's clock, or on the device's where it has none (E10, H5;
 * `cal_core::event_zone_form`, `clock`). A time that zone skips is a `gap`,
 * which both quick adds refuse with the editor's words (`gapMessage`), as the
 * editor does, instead of reading it an hour on.
 */
export function newEventStart(date: string, time: string, tzid: string | null): FieldInstant {
  const clock = seriesClockZone(tzid) === null ? DEVICE_CLOCK : { kind: 'zone' as const, tzid };
  return fieldInstant({ date, time, at: null }, clock);
}

/**
 * The zones a row takes into `calendar` outside an editor, and why it is
 * refused (DESIGN-event-time-zone.md, 3.3: E4, K2, K3, K7): the row a copy, a
 * move or a duplicate would write (a series' head; one occurrence as the
 * single it becomes there), or a file's appointment in the import list. The
 * core judges it by the editor's rule for a move to another calendar: each
 * edge writes the zone the row carries, literally; a calendar without zones
 * takes a row with times without them (K7); an all-day row is never refused.
 * `refusal` names the start's or the end's zone the calendar cannot store, or
 * an end on another clock where it keeps none of its own; it is worded by
 * `intoCalendarRefusalText`. `calendar` is `null` where its row is not known:
 * the core then reads every default.
 */
export function zonesIntoCalendar(
  row: NonNullable<Parameters<typeof openedZoneRow>[0]>,
  calendar: Parameters<typeof calendarZoneFacts>[0],
): SavedZones {
  const question: EventZoneQuestion = {
    op: 'intoCalendar',
    row: openedZoneRow(row) as EventZoneOpened,
    calendar: calendarZoneFacts(calendar),
  };
  return given(ask<SavedZones>(question), 'intoCalendar');
}

/**
 * The zones a copy takes when a change is carried to it
 * (DESIGN-event-time-zone.md, 3.6 and 3.8: E12, E7, K4, K5, K9, K12, T10;
 * `cal_core::zones_onto_copy`):
 * each edge whose zone changed (and an end on the copy's start's clock where
 * only the start changed and the copy's start moves, E9), as the copy's own
 * editor would take a pick of
 * it, and judged as its save would judge one; or why the copy does not get
 * them (the other kind, all-day, zones only read, the calendar). `after` is
 * the changed event's zones (`CarryableFields::zone`, `null` where it is
 * all-day now), `changed` the plan's fields, `repeats` whether the changed
 * event is a series: where its start's zone changed, a series copy's zones
 * are then `zoneCarry`'s and answer `unchanged` here, a single copy is
 * refused (K4); a single turning timed with a series takes a new event's
 * zone instead (`onDefault`, K4, K12, 3.8c). `copy` is the copy as read, `calendar` its calendar's row,
 * `null` where it is not known: the core then reads every default.
 *
 * `occurrence`, where one occurrence changed ("Nur diesen Termin") and the
 * copy is a series: how its paired occurrence is written (`in_place` from
 * `occurrenceWrite`, K9), with `copy` that occurrence's row (a rule it
 * carries is dropped) and `repeats` false. Carved out, it stands on its
 * series' zones, or on a new event's where it turns timed (K12); kept
 * inside, it takes the zones where its calendar keeps an occurrence's own
 * (E11). `device` is this device, for a single turning timed that its
 * calendar refuses the changed event's zones, that is carved out, or that
 * is no series where the changed event is one: it takes the zone a new
 * event takes there (`onDefault`, K12, E1).
 */
export function zonesOntoCopy(
  carried: { after: CarriedZone | null; changed: readonly CarryField[]; repeats: boolean },
  copy: NonNullable<Parameters<typeof openedZoneRow>[0]>,
  calendar: Parameters<typeof calendarZoneFacts>[0],
  occurrence: CopyOccurrence | null = null,
  device: EventZoneDevice = deviceZoneFacts(deviceZoneName(), []),
): CopyZones {
  const question: EventZoneQuestion = {
    op: 'ontoCopy',
    after: carried.after,
    changed: [...carried.changed],
    repeats: carried.repeats,
    copy: openedZoneRow(copy) as EventZoneOpened,
    calendar: calendarZoneFacts(calendar),
    occurrence,
    device,
  };
  return given(ask<CopyZones>(question), 'ontoCopy');
}

/** A zone as the form writes it (117a). */
export function spelledZone(zone: string, device: EventZoneDevice): string {
  return given(ask<string>({ op: 'spell', zone, device }), 'spell');
}

/** What a pick at `edge` does (E9); `null` where the form takes no pick
 *  there (the view says why). */
export function chooseEdgeZone(form: EventZoneForm, edge: ZoneEdge, pick: EdgePick): ZoneChosen | null {
  return ask<ZoneChosen>({ op: 'choose', form, edge, pick });
}

/** What a switch does (H8: it always goes through); `null` where an instant
 *  is not RFC 3339. `to` is the form after the switch. */
export function switchEventZones(form: EventZoneForm, to: EventZoneSituation): ZoneSwitched | null {
  return ask<ZoneSwitched>({ op: 'switch', form, to });
}

/** "Zeitzone nicht ändern" at a save's clock change (H9, H10): the start
 *  back on the rule's zone; unchanged where the save settles no clock
 *  change, `null` only where an instant is not RFC 3339. */
export function keepRuleZone(form: EventZoneForm): ZoneChosen | null {
  return ask<ZoneChosen>({ op: 'keepRuleZone', form });
}

// --- what the editors hold, as the questions name it ---

/** The calendar row's four facts about zones (T8), by their own names;
 *  `null` where no calendar is known yet, which the core reads as every
 *  default. A field an older row lacks stays out of the question, and the
 *  core gives it its default. */
export function calendarZoneFacts(
  row: Partial<Pick<EventZoneCalendar, 'time_zones' | 'end_zone' | 'occurrence_zone' | 'clears_zone'>> | null | undefined,
): EventZoneCalendar | null {
  if (row == null) return null;
  // A field left undefined goes off the wire, and the core's default reads.
  return {
    time_zones: row.time_zones,
    end_zone: row.end_zone,
    occurrence_zone: row.occurrence_zone,
    clears_zone: row.clears_zone,
  } as EventZoneCalendar;
}

/** The row an editor opened, as the core reads it: its zones, all-day, its
 *  rule and `zones_read_only`, nothing else; `null` for a new event. */
export function openedZoneRow(
  row:
    | {
        tzid?: string | null;
        end_tzid?: string | null;
        all_day: boolean;
        recurrence?: { rrule: string } | null;
        zones_read_only?: boolean;
      }
    | null
    | undefined,
): EventZoneOpened | null {
  if (row == null) return null;
  return {
    tzid: row.tzid ?? null,
    end_tzid: row.end_tzid ?? null,
    all_day: row.all_day,
    recurrence: row.recurrence ? { rrule: row.recurrence.rrule } : null,
    zones_read_only: row.zones_read_only === true,
  };
}

/** What a switch goes to (H8): the editor, the row, the calendar and the
 *  form as `form` holds them; the device, the instants and the zone state
 *  stay those of the form switched from. */
export function zoneSituationOf(form: EventZoneForm): EventZoneSituation {
  return { editor: form.editor, opened: form.opened, calendar: form.calendar, now: form.now };
}

/** The instants the fields name, as the core reads them: `null` where a
 *  field names none (a time its clock skips, half a value), never an empty
 *  text. `baselineStart` is the start a stored series is measured against
 *  (138a); `null` for a new event. */
export function zoneInstants(fields: ClockFields, baselineStart: string | null): EventZoneInstants {
  const start = fieldInstant(fields.start, fields.startClock);
  const end = fieldInstant(fields.end, fields.endClock);
  return {
    startAt: start.kind === 'at' ? start.at : null,
    endAt: end.kind === 'at' ? end.at : null,
    startCarried: fields.start.carried === true,
    endCarried: fields.end.carried === true,
    baselineStart: baselineStart === '' ? null : baselineStart,
  };
}

/**
 * What this device says about zones: its zone as the runtime reports it, and
 * the names its `Intl` refuses (old zone data), for every name the core may
 * test: the listed zones (each zone's canonical name is among them),
 * and each of `names` (the opened zones, the chosen ones, the device's).
 * `usable` is the runtime's check; tests inject their own.
 */
export function deviceZoneFacts(
  deviceZone: string | null,
  names: ReadonlyArray<string | null | undefined>,
  usable: (zone: string) => boolean = zoneUsableHere,
): EventZoneDevice {
  const refused = new Set(
    usable === zoneUsableHere
      ? unusableZones(listedZoneLabels().map((label) => label.zone), null)
      : listedZoneLabels()
          .map((label) => label.zone)
          .filter((zone) => !usable(zone)),
  );
  for (const name of [deviceZone, ...names]) {
    if (name != null && name !== '' && !usable(name)) refused.add(name);
  }
  return { zone: deviceZone, unusable: [...refused] };
}

/** The form as the core reads it, from what an editor holds. */
export function eventZoneFormOf(input: {
  editor: EventZoneEditor;
  opened: EventZoneOpened | null;
  calendar: EventZoneCalendar | null;
  /** The rule the form holds; `null` or blank for none. */
  rrule: string | null;
  allDay: boolean;
  /** The target calendar is another than the one the event opened in. */
  calendarMoved: boolean;
  device: EventZoneDevice;
  fields: ClockFields;
  baselineStart: string | null;
  state: EventZoneState;
}): EventZoneForm {
  return {
    editor: input.editor,
    opened: input.opened,
    calendar: input.calendar,
    now: { rrule: input.rrule, allDay: input.allDay, calendarMoved: input.calendarMoved },
    device: input.device,
    instants: zoneInstants(input.fields, input.baselineStart),
    state: input.state,
  };
}

/** What this session's changes (26a) are measured against: the instants
 *  and the rule the form opened with (the row's, or the occurrence's own
 *  times), `times` `null` for something new. Each answer of the core moves
 *  it along (`answeredReference`). */
export interface ZoneReference {
  times: { start: string; end: string } | null;
  rrule: string | null;
}

/** The reference a form opens with: the instants its fields name and its
 *  rule; `times` `null` for something new (`fields` `null`), or where a
 *  field names no instant. */
export function openedZoneReference(fields: ClockFields | null, rrule: string | null): ZoneReference {
  return { times: fields === null ? null : timesOf(fields), rrule: rrule ?? null };
}

/** What changed in this session, as the refusal of a series whose zone
 *  this device cannot use reads it (26a): changed times are an all-day
 *  switch and fields that name other instants than `reference`, or none,
 *  whatever clock a move put them on since; a changed rule is the form's
 *  against the reference's. Something new (`times` `null`) has changed
 *  times. */
export function zoneChangesOf(input: {
  fields: ClockFields;
  reference: ZoneReference;
  allDay: boolean;
  openedAllDay: boolean;
  rrule: string | null;
}): ZoneChanges {
  const { fields, reference, allDay, openedAllDay } = input;
  return {
    times: allDay !== openedAllDay || !sameTimes(timesOf(fields), reference.times),
    rule: (input.rrule ?? null) !== (reference.rrule ?? null),
  };
}

/** The instants the fields name, `null` where either names none. */
function timesOf(fields: ClockFields): ZoneReference['times'] {
  const start = fieldInstant(fields.start, fields.startClock);
  const end = fieldInstant(fields.end, fields.endClock);
  return start.kind === 'at' && end.kind === 'at' ? { start: start.at, end: end.at } : null;
}

/** Whether both name the same instants; never where either names none. */
function sameTimes(a: ZoneReference['times'], b: ZoneReference['times']): boolean {
  if (a === null || b === null) return false;
  return Date.parse(a.start) === Date.parse(b.start) && Date.parse(a.end) === Date.parse(b.end);
}

/** The clocks the view puts each edge's fields on. */
export function edgeClocksOf(view: EventZoneView): EdgeClocks {
  return { start: view.start.clock, end: view.end.clock };
}

/** An edge of `DEVICE_CLOCK_ZONE_VIEW`: on this device's clock, nothing to
 *  choose or to read. */
const DEVICE_CLOCK_EDGE: EdgeView = Object.freeze({
  placement: 'none',
  clock: Object.freeze({ kind: 'device' }),
  zone: null,
  unusable: null,
  notStorable: null,
  keepsZone: false,
  wait: null,
  marksUnusable: false,
});

/**
 * What a form shows of its zones where the core answers nothing: nothing to
 * choose or to read, both edges on this device's clock. Both editors ask the
 * core for every form, and it answers nothing only where an instant is not
 * RFC 3339; the save then refuses the times. The desktop's reader also
 * starts with it, until the first render reads the core.
 */
export const DEVICE_CLOCK_ZONE_VIEW: EventZoneView = Object.freeze({
  kind: 'single',
  start: DEVICE_CLOCK_EDGE,
  end: DEVICE_CLOCK_EDGE,
  calendarRefuses: null,
  endZoneRefused: false,
  ruleZone: null,
  readOnly: null,
});

/** The names an edge's list marks as refused on this device (`EdgeView.
 *  marksUnusable`): `listed` and `zone` as `unusableZones` takes them; none
 *  where the core says the list marks nothing there (a single, H5). */
export function edgeListUnusable(edge: EdgeView, listed: readonly string[], zone: string | null): string[] {
  return edge.marksUnusable ? unusableZones(listed, zone) : [];
}

// --- the fields after an answer ---

/**
 * The fields with the core's moves applied: each moving edge to its new
 * clock, keeping its instant or its typed values as the core says. Two edges
 * that move alike move as a pair (`keepingInstants` carries both as typed
 * where either names no instant); edges that move by different modes move
 * one by one, each alone.
 */
export function applyEdgeMoves(fields: ClockFields, moves: EdgeMoves): ClockFields {
  const { start, end } = moves;
  const by = (keep: 'instants' | 'wall_times') => (keep === 'instants' ? keepingInstants : keepingWallTimes);
  if (start !== undefined && end !== undefined && start.keep === end.keep) {
    return by(start.keep)(fields, { start: start.clock, end: end.clock });
  }
  let moved = fields;
  if (start !== undefined) moved = by(start.keep)(moved, { start: start.clock } satisfies Partial<EdgeClocks>);
  if (end !== undefined) moved = by(end.keep)(moved, { end: end.clock } satisfies Partial<EdgeClocks>);
  return moved;
}

// --- the shell's steps around the answers ---

/** What the weekday question needs of the series as the form holds it. */
export interface RuleFacts {
  /** The rule the form holds now (after an answer, the answer's). */
  rrule: string;
  /** The exceptions the form holds (the occurrences left out). */
  exceptions: string[];
  /** Whether the series' calendar stores its end as a date
   *  (`endsByDateOf`, 140a). */
  endsByDate: boolean;
  /** Where the fields hold one occurrence of the series: a whole series
   *  opened from an occurrence (2d-2) shows that occurrence's times, and
   *  the series' clock change is asked about its own start. `null` where
   *  the fields hold the series' own start. An editor whose series has not
   *  loaded yet asks nothing: it loads the series first, as its save does. */
  fromOccurrence: FromOccurrence | null;
}

/** The series behind fields that hold one of its occurrences. */
export interface FromOccurrence {
  /** The series' own start as the form holds it now: as loaded, after an
   *  answer the answer's (`ZoneApplied.answer.start`). */
  seriesStart: string;
  /** Whether the occurrence is a changed one: it keeps its own times when
   *  the series moves onto another clock (95a moves only its slot). */
  changed: boolean;
}

/** The series a clock change was asked about, where the fields hold one of
 *  its occurrences: an answer moves that occurrence as it moves every one,
 *  by its wall minutes from its time on the old clock (`movedSlots`, stage
 *  13), and the fields follow it. The series' own start (its first
 *  occurrence) goes where the answer puts it, and a changed occurrence
 *  keeps its own times. */
export interface OccurrenceOf extends Omit<SlotMoveQuestion, 'movedMinutes' | 'slots'> {
  changed: boolean;
}

/** An answer that writes something. */
export type ChangedAnswer = Extract<ClockChangeAnswer, { outcome: 'changed' }>;

/** The weekday question as a step asks it (138a, H9). */
export interface AskedClockChange {
  /** The core's question and its two answers. */
  change: SeriesClockChange;
  /** The start it is asked about, the series' own: the weekday question's
   *  words name it (`weekdayQuestion`'s `start`). */
  start: string;
  /** The rule it is asked over, the form's (`RuleFacts.rrule`). */
  rrule: string;
  /** The series whose occurrence the fields hold, where they hold one. The
   *  answer goes to `appliedAnswer` with the whole question. */
  occurrenceOf: OccurrenceOf | null;
}

/** The rule the core is asked with: without an end typed in this form
 *  (`ask.typedEnd`, 141a). */
function askedRule(ask: ZoneAsk, rule: RuleFacts): { rrule: string; until: string | null } {
  const until = ask.typedEnd ? untilTextOf(rule.rrule) : null;
  return { rrule: until === null ? rule.rrule : ruleWithoutUntil(rule.rrule), until };
}

/** The weekday question about the series' own start, or `null` where that
 *  start names no instant. */
function askedClockChange(ask: ZoneAsk, fields: ClockFields, rule: RuleFacts): AskedClockChange | null {
  const from = rule.fromOccurrence;
  const start = from === null ? fieldInstant(fields.start, fields.startClock) : null;
  const asked = from !== null ? from.seriesStart : start?.kind === 'at' ? start.at : null;
  if (asked === null) return null;
  const change = clockChangeOf(ask, asked, rule);
  if (change === null) return null;
  const occurrenceOf =
    from === null
      ? null
      : {
          rrule: askedRule(ask, rule).rrule,
          start: from.seriesStart,
          fromTzid: ask.fromTzid,
          toTzid: ask.toTzid,
          endsByDate: rule.endsByDate,
          changed: from.changed,
        };
  return { change, start: asked, rrule: rule.rrule, occurrenceOf };
}

/** Where an answer about the series' own start puts the start the fields
 *  hold: the answer's own start, or, where the fields hold one occurrence,
 *  where the core moves that occurrence. `null` where that start names no
 *  instant. */
function startOnTheFields(
  fields: ClockFields,
  answer: ChangedAnswer,
  occurrenceOf: OccurrenceOf | null,
): string | null {
  if (occurrenceOf === null) return answer.start;
  const start = fieldInstant(fields.start, fields.startClock);
  if (start.kind !== 'at') return null;
  if (occurrenceOf.changed) return start.at;
  // The series' first occurrence is its start, which the answer places.
  if (Date.parse(start.at) === Date.parse(occurrenceOf.start)) return answer.start;
  const moved = movedSlots({
    rrule: occurrenceOf.rrule,
    start: occurrenceOf.start,
    fromTzid: occurrenceOf.fromTzid,
    toTzid: occurrenceOf.toTzid,
    endsByDate: occurrenceOf.endsByDate,
    movedMinutes: answer.movedMinutes,
    slots: [start.at],
  });
  return moved?.[0]?.to ?? start.at;
}

/**
 * What moving the series' rule onto the clock the core names writes (138a):
 * the weekday question and its two answers, asked with the series' start
 * (`start`; the steps ask with the fields' start, or that of
 * `rule.fromOccurrence`). A rule whose end is a day typed in this form
 * (`ask.typedEnd`, 141a) is asked without that end, and every answer gets
 * the typed day back. `null` where the start names no instant.
 */
export function clockChangeOf(ask: ZoneAsk, start: string, rule: RuleFacts): SeriesClockChange | null {
  const { rrule, until } = askedRule(ask, rule);
  const asked = seriesClockChange({
    rrule,
    start,
    exceptions: rule.exceptions,
    fromTzid: ask.fromTzid,
    toTzid: ask.toTzid,
    endsByDate: rule.endsByDate,
  });
  return asked === null || until === null ? asked : withTypedEnd(asked, until);
}

/** The answer written without asking, or why none can be written (20a):
 *  the weekday question is asked only where `change.asks`. */
function writtenAnswer(
  change: SeriesClockChange,
): { kind: 'written'; answer: ChangedAnswer } | { kind: 'refused'; reason: ClockChangeRefusal } | null {
  const answers = change.asks ? [change.asNow, change.asRule] : [change.asNow];
  const written = answers.find((answer): answer is ChangedAnswer => answer.outcome === 'changed');
  if (written !== undefined) return change.asks ? null : { kind: 'written', answer: written };
  const first = answers[0];
  return { kind: 'refused', reason: first.outcome === 'refused' ? first.reason : 'unreadable' };
}

/** What a pick in the zone list does (it asks or waits at once, H8). */
export type ZonePickStep =
  /** The form takes no pick here; the view says why (its `wait`, no picker,
   *  H3). */
  | { kind: 'none' }
  /** The zone in effect chosen again: nothing changes and nothing unlinks
   *  (120a). */
  | { kind: 'unchanged' }
  /** No answer of the weekday question can be written (20a): nothing
   *  applies. */
  | { kind: 'refused'; reason: ClockChangeRefusal }
  /** The pick goes through. Where `question` is set, the weekday question is
   *  asked first, and nothing applies unless it is answered
   *  (`appliedAnswer`); otherwise `applied` is the form after the pick. */
  | {
      kind: 'picked';
      follower: ZoneEdge | null;
      moves: EdgeMoves;
      question: AskedClockChange | null;
      applied: ZoneApplied | null;
      /** The pick's state and fields, before any answer. */
      state: EventZoneState;
      fields: ClockFields;
    };

/** The form after an answer: the zone state, the fields and, where the core
 *  moved the series' rule onto the new clock, the rule and the exceptions it
 *  wrote, with the answer itself. */
export interface ZoneApplied {
  state: EventZoneState;
  fields: ClockFields;
  /** The rule and the exceptions as the answer wrote them; `null` where no
   *  answer was asked for. */
  series: Omit<ClockChangeApplied, 'fields'> | null;
  /** The answer applied, asked or written without a question, about the
   *  series' own start; `null` where none was asked for. The editor keeps it
   *  for the save as it keeps an answer chosen in the weekday question
   *  (`nextZoneAnswer`): its `movedMinutes` moves the changed occurrences'
   *  slots (95a) and the copies (143a), and its start is the series' start
   *  from now on (`FromOccurrence.seriesStart`). */
  answer: ChangedAnswer | null;
  /** Whether the answer moved the start the fields hold: the pick's words
   *  then say where it begins now (`zonePickAnnouncement`'s `startMoved`). */
  startMoved: boolean;
  /** Where the answer put the start the fields hold, the start the form is
   *  measured against from now on: the core's `baselineStart`, and for a
   *  whole series opened from an occurrence the occurrence an edit of the
   *  fields is read against. On the series' own form it is the answer's
   *  start. `null` where no answer applied, or where the fields hold an
   *  occurrence whose start names no instant: the baseline stays. */
  baselineStart: string | null;
  /** What the answer moved: the form's instants and rule before it
   *  (`from`) and after it (`to`), for `answeredReference`. `null` where no
   *  answer applied. */
  moved: { from: ZoneReference; to: ZoneReference } | null;
}

/** The form after a pick or a keep that applied no answer. */
function unanswered(state: EventZoneState, fields: ClockFields): ZoneApplied {
  return { state, fields, series: null, answer: null, startMoved: false, baselineStart: null, moved: null };
}

/** A pick at `edge` (E9, 138a): the core's answer, the fields moved, and the
 *  weekday question where the core asks it. `fields` and `rule` are the
 *  form's now. */
export function pickEdgeZone(
  form: EventZoneForm,
  edge: ZoneEdge,
  pick: EdgePick,
  fields: ClockFields,
  rule: RuleFacts,
): ZonePickStep {
  const chosen = chooseEdgeZone(form, edge, pick);
  if (chosen === null) return { kind: 'none' };
  if (chosen.unchanged) return { kind: 'unchanged' };
  const moved = applyEdgeMoves(fields, chosen.moves);
  const step = {
    kind: 'picked' as const,
    follower: chosen.follower,
    moves: chosen.moves,
    state: chosen.state,
    fields: moved,
  };
  const unasked = { ...step, question: null, applied: unanswered(chosen.state, moved) };
  if (chosen.ask === null) return unasked;
  // The core asks only where the start names an instant it got on its clock.
  const question = askedClockChange(chosen.ask, fields, rule);
  if (question === null) return unasked;
  const written = writtenAnswer(question.change);
  if (written?.kind === 'refused') return { kind: 'refused', reason: written.reason };
  if (written === null) return { ...step, question, applied: null };
  return {
    ...step,
    question: null,
    applied: appliedAnswer(chosen.state, moved, written.answer, question),
  };
}

/** The form after the weekday question's answer (`asRule` or `asNow`):
 *  `state` is the one the question was asked for, `fields` the fields it
 *  was asked over, `question` the step's (where the fields hold an
 *  occurrence, it moves as the series' answer moves it). `null` for an
 *  answer that cannot be written. */
export function appliedAnswer(
  state: EventZoneState,
  fields: ClockFields,
  answer: ClockChangeAnswer,
  question: Pick<AskedClockChange, 'rrule' | 'occurrenceOf'>,
): ZoneApplied | null {
  if (answer.outcome !== 'changed') return null;
  const placed = startOnTheFields(fields, answer, question.occurrenceOf);
  const before = fieldInstant(fields.start, fields.startClock);
  const applied = applyClockChange(fields, { ...answer, start: placed ?? answer.start });
  if (applied === null) return null;
  const { fields: moved, ...series } = applied;
  const startMoved = placed !== null && before.kind === 'at' && Date.parse(placed) !== Date.parse(before.at);
  return {
    state,
    fields: moved,
    series,
    answer,
    startMoved,
    baselineStart: placed,
    moved: {
      from: { times: timesOf(fields), rrule: question.rrule },
      to: { times: timesOf(moved), rrule: series.rrule },
    },
  };
}

/** What the changes are measured against after an answer (26a): the
 *  answer's own moves are no change of the user's, as the core works them
 *  out on the series' real clock. Where the form still stood on the
 *  reference, the times and the rule each move along with the answer; a
 *  time or a rule changed before it stays changed. */
export function answeredReference(reference: ZoneReference, applied: ZoneApplied): ZoneReference {
  const { moved } = applied;
  if (moved === null) return reference;
  return {
    times: sameTimes(reference.times, moved.from.times) ? moved.to.times : reference.times,
    rrule: (reference.rrule ?? null) === (moved.from.rrule ?? null) ? moved.to.rrule : reference.rrule,
  };
}

/** What a switch does (H8): it always goes through; its wait or its
 *  question comes at the save. `null` where an instant is not RFC 3339.
 *  `fields` are the ones given with `moves` applied. Where `dropsAnswer` is
 *  set and the shell kept the fields as they stood before the first answer
 *  (`unanswered`), those come back instead (H11): first onto the clocks the
 *  fields stand on now, keeping their instants, or their dates where the
 *  form is all-day, then they take `moves`; `timesBack` says so, and the
 *  shell takes back the rest it kept with them (`ZoneSwitched.dropsAnswer`).
 *  Without `unanswered` (a pick that asked nothing set the rule's clock, so
 *  no answer moved anything) the fields given take `moves`. */
export function switchEdgeZones(
  form: EventZoneForm,
  to: EventZoneSituation,
  fields: ClockFields,
  unanswered: ClockFields | null = null,
): (ZoneSwitched & { fields: ClockFields; timesBack: boolean }) | null {
  const switched = switchEventZones(form, to);
  if (switched === null) return null;
  const back = switched.dropsAnswer ? unanswered : null;
  const from =
    back === null ? fields : onEdgeClocks(back, clocksOf(fields), form.now.allDay ? 'wall_times' : 'instants');
  return { ...switched, fields: applyEdgeMoves(from, switched.moves), timesBack: back !== null };
}

/** What a switch of the scope away from the whole series or from "Diesen
 *  und alle folgenden" puts back (H11, 2g-2d, K8): the form as it stood
 *  before the first answer given while the scope is chosen in the form —
 *  the fields as they were shown, and what the answers changed besides. Each editor keeps it from that first answer on
 *  (`applyZoneApplied`) until a switch brings it back. */
export interface ZoneUnanswered {
  fields: ClockFields;
  rrule: string | null;
  exceptions: string[] | null;
  zoneAnswer: ZoneAnswer | null;
  zoneReference: ZoneReference;
  zoneBaseline: string | null;
  /** The start the rule was set at then (`RuleSetAt`). */
  ruleSetAt: RuleSetAt | null;
}

/**
 * "Anwenden auf" set to another scope (H8, H11): the switch the core makes
 * from `from`, the form as the scope it leaves reads it, to the scope chosen
 * (`toWith`, that form with the rule given), from the fields as shown. Where
 * leaving takes the answers back (`timesBack`) and the form kept itself as
 * it stood before the first (`unanswered`), that comes back (`back`), and the
 * switch is made again onto the rule it brings: whether it repeats decides
 * the clocks there. `switched` is `null` where an instant is not RFC 3339.
 */
export function switchScopeZones(args: {
  from: EventZoneForm;
  toWith: (rrule: string | null) => EventZoneForm;
  rrule: string | null;
  fields: ClockFields;
  unanswered: ZoneUnanswered | null;
}): {
  switched: ReturnType<typeof switchEdgeZones>;
  back: ZoneUnanswered | null;
} {
  const { from, toWith, fields, unanswered } = args;
  const switchTo = (rrule: string | null, kept: ClockFields | null) =>
    switchEdgeZones(from, zoneSituationOf(toWith(rrule)), fields, kept);
  const asIs = switchTo(args.rrule, unanswered?.fields ?? null);
  const back = asIs?.timesBack ? unanswered : null;
  return { switched: back === null ? asIs : switchTo(back.rrule, back.fields), back };
}

/** What the save does next, after the gaps (the shell's own check). */
export type ZoneSaveStep =
  /** An instant the core cannot read: the editors refuse as for a time the
   *  clock skips. */
  | { kind: 'none' }
  /** The core refuses the save (E4, H3, T4, 26a); nothing is written.
   *  `readOnly` is the view's, for the words: under lines to read no zone
   *  can be chosen (`zoneSaveRefusalText`). `undo` is `'start'` where the
   *  refusal asks for another zone at the start (`unusable`) but that
   *  picker waits for the moved start (138a): the start goes back first
   *  ("Nach Stufe 3: kleine Reste", R3). */
  | { kind: 'refused'; refusal: ZoneSaveRefusal; readOnly: ReadOnlyReason | null; undo?: 'start' }
  /** The series' new clock waits (138a): asked "Ohne neue Zeitzone
   *  speichern?" (H10). `ruleZone` is the zone the series stays on;
   *  `refusal` the refusal of this form that keeping that zone cures,
   *  `null` where none; where it is the new start zone's (`not_storable`),
   *  the question says it as its reason (`keepRuleZoneQuestion`). A wait
   *  for valid times is the refusal of the times instead. */
  | { kind: 'wait'; wait: ZoneWait; ruleZone: string | null; refusal: ZoneSaveRefusal | null }
  /** The new clock waits for the moved start, and keeping the series' zone
   *  instead (H10's "Ja") would be refused: neither saves now
   *  (`keepRuleZoneRefusedText`). `refusal` is the kept form's; `undo` what
   *  ends the wait: the start put back (the save then asks about the new
   *  zone, or refuses it), or, for a series that opened all-day, all-day
   *  back on (it saves without a zone) or another calendar, as the core
   *  waits for its start whatever it says (138a). */
  | { kind: 'keepRefused'; refusal: ZoneSaveRefusal; ruleZone: string | null; undo: 'start' | 'allDay' }
  /** The weekday question first (H9): its answer applies with
   *  `appliedAnswer` and the question, "Zeitzone nicht ändern" with
   *  `keepRuleZoneStep`, and Escape saves nothing. `ruleZone` and `newZone`
   *  are the clocks it moves between. `keepRefusal` is why keeping the
   *  series' zone would be refused too: the question then leaves "Zeitzone
   *  nicht ändern" out and says why (`weekdayQuestion`'s `keepRefused`). */
  | {
      kind: 'ask';
      question: AskedClockChange;
      state: EventZoneState;
      ruleZone: string | null;
      newZone: string | null;
      keepRefusal: ZoneSaveRefusal | null;
    }
  /** The series' rule moves onto the new clock without a question: apply
   *  `applied`, then save again. */
  | { kind: 'apply'; applied: ZoneApplied }
  /** Nothing pending: write these zones. */
  | { kind: 'write'; saved: SavedZones };

/**
 * The save's zone step (H8 to H10): refused first, else the series' clock
 * change a switch left pending (it waits or asks), else the zones to write.
 * Where the new clock waits for the moved start, no zone can be picked at the
 * start, so keeping the series' zone (H10) comes before a refusal it cures;
 * a refusal keeping leaves comes first where the end, whose picker does not
 * wait, can meet it as it stands (`metAtTheEnd`). A clock change whose
 * answers cannot be written is asked all the same, so cancelling stays open,
 * and "Zeitzone nicht ändern" where keeping can be saved. The core keeps the
 * series' zone wherever it settles a clock change (only a picker's start
 * does, the whole series' or, since K8, the tail's; a switch between them
 * takes the answer back, H11), so H10's "Ja" and "Zeitzone nicht ändern"
 * always apply.
 */
export function zoneSaveStep(
  form: EventZoneForm,
  changed: ZoneChanges,
  fields: ClockFields,
  rule: RuleFacts,
): ZoneSaveStep {
  const saved = eventZonesToSave(form, changed);
  if (saved === null) return { kind: 'none' };
  const pending = saved.clockChange;
  if (pending === undefined) {
    return saved.refusal === undefined ? { kind: 'write', saved } : refused(form, saved.refusal);
  }
  // Why the save would be refused with the series' zone kept; the core
  // answers none only where it cannot read an instant, as the save above.
  const keep = keepRuleZone(form);
  if (keep === null) return { kind: 'none' };
  const kept = eventZonesToSave({ ...form, state: keep.state }, changed)?.refusal ?? null;
  const ruleZone = pending.ask.fromTzid;
  // The new clock waits for the moved start (138a): until it is saved, no
  // zone can be picked at the start, so "Wähle eine andere Zeitzone" could
  // not be followed there. "Ja" keeps the series' zone and saves (H10): it
  // comes before a refusal that keeping cures. Where keeping is refused
  // too, that is said instead, unless the end, whose picker does not wait
  // while the start stands alone, can meet it there.
  if (pending.wait === 'start') {
    if (kept === null) return { kind: 'wait', wait: 'start', ruleZone, refusal: saved.refusal ?? null };
    if (metAtTheEnd(form, kept)) return refused(form, kept);
    const undo = form.opened?.all_day === true ? 'allDay' : 'start';
    return { kind: 'keepRefused', refusal: kept, ruleZone, undo };
  }
  if (saved.refusal !== undefined) return refused(form, saved.refusal);
  if (pending.wait !== null) return { kind: 'wait', wait: pending.wait, ruleZone, refusal: null };
  // The core settles a change only where the start names an instant.
  const question = askedClockChange(pending.ask, fields, rule);
  if (question === null) return { kind: 'none' };
  const written = writtenAnswer(question.change);
  if (written?.kind === 'written') {
    const applied = appliedAnswer(pending.answered, fields, written.answer, question);
    if (applied !== null) return { kind: 'apply', applied };
  }
  return {
    kind: 'ask',
    question,
    state: pending.answered,
    ruleZone,
    newZone: pending.ask.toTzid,
    keepRefusal: kept,
  };
}

/** A refusal with why the form's zones are only read, if they are, and
 *  whether the start must go back before its zone can be chosen: the
 *  start's picker waits for a moved start (138a), so "Wähle eine andere
 *  Zeitzone" alone could not be followed (R3). A series that opened all-day
 *  stands on this device's zone, which is never unusable here. */
function refused(form: EventZoneForm, refusal: ZoneSaveRefusal): ZoneSaveStep {
  const view = eventZoneView(form);
  const readOnly = view?.readOnly ?? null;
  const startWaits = refusal.reason === 'unusable' && view?.start.wait === 'start' && form.opened?.all_day !== true;
  return startWaits ? { kind: 'refused', refusal, readOnly, undo: 'start' } : { kind: 'refused', refusal, readOnly };
}

/** Whether the kept form's `refusal` can be met at the end now: it is the
 *  end's own zone (`not_storable` or `keeps_zone` there), and the end's
 *  picker takes a pick, as the core's view says. The end then stands alone,
 *  so keeping leaves it as it shows, and the refusal's words ("Wähle eine
 *  andere Zeitzone …") hold for it. Never `end_zone`: kept, it compares the
 *  end with the series' zone, which no field shows, so a pick of the shown
 *  start's zone would meet it again. */
function metAtTheEnd(form: EventZoneForm, refusal: ZoneSaveRefusal): boolean {
  if (refusal.reason !== 'not_storable' && refusal.reason !== 'keeps_zone') return false;
  if (refusal.edge !== 'end') return false;
  const end = eventZoneView(form)?.end;
  return end !== undefined && end.placement === 'picker' && end.wait === null;
}

/** "Zeitzone nicht ändern" at the save's weekday question (H9), and "Ja" at
 *  "Ohne neue Zeitzone speichern?" (H10): the start back on the rule's zone,
 *  the fields moved with it; then the save goes on. `null` only where an
 *  instant is not RFC 3339, which the save step already answered with
 *  `none`. */
export function keepRuleZoneStep(form: EventZoneForm, fields: ClockFields): ZoneApplied | null {
  const kept = keepRuleZone(form);
  if (kept === null) return null;
  return unanswered(kept.state, applyEdgeMoves(fields, kept.moves));
}
