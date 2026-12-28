/**
 * Carrying a saved change to the other copies of a group (`DESIGN-event-groups.md`,
 * Stufe 2), once the user said yes: one pass over the copies still outstanding. What each
 * copy gets is `groupCarry.ts`'s to say; this writes it, ties the new rows together and
 * says what came of it. Both surfaces run it and only show what it answers.
 */

import { organizerOf } from './derivedCreate';
import { colourOf } from './eventColour';
import type { DetachOccurrence } from './eventDetach';
import {
  carriedSplitDoubt,
  waitsIn,
  type SeriesSplit,
  type SeriesSplitOutcome,
} from './eventSplit';
import {
  eventWriteErrorMessage,
  eventWriteFailureReason,
  exceptionsLossOf,
  writeNeverLanded,
} from './eventWriteError';
import {
  calendarZoneFacts,
  deviceZoneFacts,
  type CopyZones,
  type EventZoneDevice,
} from './eventZoneForm';
import { deletionsBackSentence, exceptionsLossSentences } from './exceptionsLoss';
import {
  carryOnto,
  carryTargetKey,
  copyZonesCarry,
  copyZonesReport,
  copyZonesVerdict,
  futureCarryFor,
  occurrenceCarryFor,
  occurrenceWrites,
  textFields,
  zoneRefusalText,
  zoneVerdictFor,
  type CarriedZone,
  type CarryableFields,
  type CarryPlan,
  type CarryScope,
  type CarryTarget,
  type CopyZonesAsked,
  type FutureCopiesAsked,
  type FutureZoneVerdict,
  type OccurrenceCopiesAsked,
  type ZoneSeriesRefused,
} from './groupCarry';
import type { CalendarEvent } from './generated/CalendarEvent';
import type { CalendarRow } from './generated/CalendarRow';
import { inviteWayOf } from './invitationWay';
import { detachedOccurrenceKeptSentence } from './movedOriginals';
import { invitationLocked } from './notifyAttendees';
import { deviceZoneName, endsByDateOf, seriesIdOf } from './recurrence';
import { seriesIdAfterSave, type EventSaveOptions } from './savedEventIds';
import {
  cutoffDay,
  planSeriesSplit,
  readSeriesRows,
  tailSeriesFor,
  TailShiftRefusedError,
  type SeriesRows,
  type SeriesRowsRequest,
} from './seriesSplit';
import type { ZoneMove } from './seriesZoneForm';
import { createsInSteps, type StepWriteWait } from './stepWrite';
import {
  changedOccurrencesOf,
  readWhole,
  SeriesNotLoadedError,
  type AnewReads,
} from './writtenAnew';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** One appointment on its way into a group: its reference and its signature now. */
export interface NewGroupMember {
  calendar_id: string;
  /** Series master id. */
  event_id: string;
  title: string;
  starts_at: string;
}

/** What a pass needs of the surface it runs on. */
export interface CarryHost {
  getEventById: (id: string, calendarId: string) => Promise<CalendarEvent | null | undefined>;
  getSeriesRows: (request: SeriesRowsRequest) => Promise<SeriesRows<CalendarEvent>>;
  getWholeSeries: AnewReads<CalendarEvent>['getWholeSeries'];
  updateEvent: (
    event: CalendarEvent,
    previousCalendarId: string,
    options?: EventSaveOptions<CalendarEvent>,
  ) => Promise<CalendarEvent>;
  detachOccurrence: (detach: DetachOccurrence) => Promise<CalendarEvent>;
  splitSeries: (split: SeriesSplit) => Promise<SeriesSplitOutcome>;
  /** `bookkeeping`: no "these are not the same appointment" stays behind. */
  ungroupEvent: (calendarId: string, eventId: string, bookkeeping: boolean) => Promise<unknown>;
  eventGroupsForEvents: (events: NewGroupMember[]) => Promise<({ id: string } | null)[]>;
  groupEvents: (members: NewGroupMember[]) => Promise<unknown>;
  /** `waitingWords`' own. */
  withWaiting: (
    sentence: string,
    saved: readonly CalendarEvent[],
    t: Translate,
    options?: { many?: boolean },
  ) => Promise<string>;
  /** The "please wait" dialog while a copy's new series is created in steps (decisions
   *  227, 265). */
  wait: StepWriteWait;
  /** Keeps that dialog open from the first copy that needs it to the end of the pass;
   *  what it answers closes it. */
  hold: () => () => Promise<void>;
  /** Whether the surface is still on screen. Once it is not, no further copy is written;
   *  what was written is still tied together and said. */
  stillOpen: () => boolean;
  /** A copy's failure, to show while the pass goes on. */
  failed: (sentence: string) => void;
}

/** What is carried, and what was offered for it. */
export interface CarryRequest {
  groupId: string;
  scope: CarryScope;
  /** The changed occurrence's slot, or where the series was cut. */
  occurrence: string | null;
  /** The anchor's own new row, where its save made one. */
  successor: NewGroupMember | null;
  plan: CarryPlan;
  /** The copies the user said yes to. */
  targets: readonly CarryTarget[];
  before: CarryableFields;
  after: CarryableFields;
  zoneMove: ZoneMove | null;
  /** Whether the copies were offered the series' zone (stage 13). */
  zoneOffered: boolean;
  copyZones: CopyZonesAsked | null;
  occurrences: OccurrenceCopiesAsked | null;
  future: FutureCopiesAsked | null;
  /** The zone the sentences name. */
  zonesTo: CarriedZone | null;
  calendars: readonly CalendarRow[];
  language: string;
  t: Translate;
}

/** What the passes so far came to. */
export interface CarriedSoFar {
  /** The copies written. */
  done: number;
  /** The copies still outstanding; `null` before the first pass. */
  pending: readonly CarryTarget[] | null;
  /** The rows written anew, so that a retry ties the whole set together. */
  created: readonly NewGroupMember[];
  /** What was said of copies that may show twice, or got deleted occurrences back: they
   *  are not offered again, so nothing else names them. */
  doubts: readonly string[];
  /** The same for copies that did not get the zone (146a), had no occurrence there (K11)
   *  or whose rule cannot move (193). */
  zoneNotes: readonly string[];
  /** The copies of somebody else's invitation, left as they are: still outstanding, and
   *  named on their own, as `partly` does not say why. */
  foreign: readonly CarryTarget[];
  /** The copies whose own row went out and whose answer was lost (3.9b), by
   *  `carryTargetKey`: one with no occurrence there on a retry moved with that write. */
  lostWrites: ReadonlySet<string>;
}

export const NOTHING_CARRIED: CarriedSoFar = {
  done: 0,
  pending: null,
  created: [],
  doubts: [],
  zoneNotes: [],
  foreign: [],
  lostWrites: new Set(),
};

/** How a pass ended, where it did not simply write every copy, and its sentence. */
export interface CarryOutcome {
  /** `partly`: some copies are still to be written. `regroup`: every copy was written, only
   *  the new rows are not tied together yet. `written`: nothing is left to try again, but
   *  something was said that has to stay readable. */
  kind: 'partly' | 'regroup' | 'written';
  sentence: string;
}

export interface CarryPass {
  soFar: CarriedSoFar;
  /** `null`: every copy was written, and nothing more is to be read. */
  outcome: CarryOutcome | null;
  /** The copies whose series would lose occurrences (decision 251), or more changed ones
   *  than the offer named, each with its sentence: asked about once, after every other
   *  copy. */
  asked: { target: CarryTarget; lost: string }[];
  /** What it came to. `outcome` says with it which copies wait for their provider. */
  sentence: string;
  /** What is said after `sentence`. */
  tail: string;
  /** The same with the last failure, for a surface that does not say it otherwise. */
  rest: string;
  /** What still has to be said where the surface was closed meanwhile. */
  closed: string;
}

type Copy = CalendarEvent & CarryableFields;

/** `left`: nothing more is to be done to this copy, and it does not count as written.
 *  `loses`: nothing was written, for so many changed occurrences would be lost, which is
 *  more than the offer named. */
type CopyResult = 'written' | 'left' | 'unreadable' | { loses: number };

/** What is known of one copy's write, should it fail. */
interface Attempt {
  /** The user agreed to what its series loses. */
  agreed: boolean;
  /** Only a write of its whole series asks; a split's cut says its sentence instead (a
   *  yes would write its new series again). */
  askable: boolean;
  /** Its own occurrence, single or tail was sent. */
  sent: boolean;
  /** The slot it was taken out of its series at. */
  carvedAt: string | null;
}

interface Running {
  host: CarryHost;
  request: CarryRequest;
  /** Whether an earlier pass tried these copies already. */
  retried: boolean;
  lostWrites: Set<string>;
  today: string;
  device: EventZoneDevice | undefined;
  created: NewGroupMember[];
  /** The rows as their saves gave them back: some may wait for their provider. */
  saved: CalendarEvent[];
  unsure: string[];
  zoneLines: string[];
}

const calendarOf = ({ request }: Running, target: CarryTarget): CalendarRow | undefined =>
  request.calendars.find((calendar) => calendar.id === target.calendar_id);

const nameIn = (calendars: readonly CalendarRow[], id: string): string =>
  calendars.find((calendar) => calendar.id === id)?.name ?? id;

/** Every copy bears the same title, so its calendar is what names it. */
const nameOf = ({ request }: Running, target: CarryTarget): string =>
  nameIn(request.calendars, target.calendar_id);

/** Writes a copy. Nothing the pass does afterwards needs it to have arrived, so it can wait
 *  for its provider like any other edit. */
async function save(
  run: Running,
  target: CarryTarget,
  event: CalendarEvent,
  before: CalendarEvent,
): Promise<CalendarEvent> {
  const options = { before, mayWait: true };
  const saved = await run.host.updateEvent(event, target.calendar_id, options);
  run.saved.push(saved);
  return saved;
}

const memberOf = (event: CalendarEvent): NewGroupMember => ({
  calendar_id: event.calendar_id,
  event_id: event.id,
  title: event.title,
  starts_at: event.start,
});

/** What a copy keeps of its own in a row written anew. */
const keepsItsOwn = (copy: Copy) => ({
  ...colourOf(copy),
  reminders: copy.reminders,
  sound: null,
  attendees: copy.attendees,
  send_invitations: false,
  ...organizerOf(copy),
  ...inviteWayOf(copy),
});

/** Names the copy where the zones it got differ from the ones offered; whether it did. */
function sayZones(
  run: Running,
  target: CarryTarget,
  said: {
    verdict: FutureZoneVerdict;
    offered: FutureZoneVerdict | null;
    copy: Copy;
    written: boolean;
  },
): boolean {
  const { plan, after, zonesTo, t } = run.request;
  const line = copyZonesReport({
    ...said,
    calendar: nameOf(run, target),
    changed: plan.changed,
    after,
    zonesTo,
    t,
  });
  if (line) run.zoneLines.push(line);
  return Boolean(line);
}

/** Says which deleted occurrences came back with the write (decision 253). */
function sayBack(run: Running, target: CarryTarget, saved: CalendarEvent): void {
  const { language, t } = run.request;
  const back = deletionsBackSentence(saved, saved.title, language, t);
  if (back) run.unsure.push(`${nameOf(run, target)}: ${back}`);
}

/** Says that the occurrence `detached` stands for is still in its series. */
function sayKept(run: Running, detached: CalendarEvent): void {
  const { calendars, t } = run.request;
  const kept = detachedOccurrenceKeptSentence(detached, (id) => nameIn(calendars, id), t);
  if (kept) run.unsure.push(kept);
}

/** A copy whose own row carries the change from the cut on goes into the new group. */
async function joinsNewRows(
  run: Running,
  target: CarryTarget,
  eventId: string,
  row: { title: string; start: string },
): Promise<void> {
  // On its way straight into another group: nobody ruled that they differ.
  await run.host.ungroupEvent(target.calendar_id, eventId, true).catch(() => undefined);
  run.created.push({
    calendar_id: target.calendar_id,
    event_id: eventId,
    title: row.title,
    starts_at: row.start,
  });
}

/** "Nur diesen Termin": the copy's occurrence at the slot. */
async function toOccurrence(
  run: Running,
  target: CarryTarget,
  current: Copy,
  slot: string,
  attempt: Attempt,
): Promise<CopyResult> {
  const { host, request } = run;
  const { before, after, plan, occurrences, t } = request;
  const key = carryTargetKey(target);
  const { rows } = await readSeriesRows(current, host.getSeriesRows);
  const carried = occurrenceCarryFor<Copy>({
    copy: current,
    slot,
    slotAllDay: occurrences?.slotAllDay ?? before.all_day,
    rows,
    calendar: calendarOf(run, target),
    before,
    after,
    changed: plan.changed,
    device: run.device,
  });
  if (carried.kind === 'none') {
    if (carried.reason !== 'no_occurrence') return 'unreadable';
    // It moved with the earlier write, whose answer was lost.
    if (run.lostWrites.has(key)) return 'written';
    run.zoneLines.push(
      t('dialogs.eventGroupCarry.noOccurrence', { calendar: nameOf(run, target) }),
    );
    return 'left';
  }
  const said = {
    verdict: carried.verdict,
    offered: occurrences?.verdicts[key] ?? null,
    copy: carried.row,
  };
  if (!occurrenceWrites(carried.verdict, plan.changed)) {
    // Only its zones were to change, and it stands on them or cannot take them. On a
    // retry, standing on them means that the earlier write arrived.
    return sayZones(run, target, { ...said, written: false }) || !run.retried ? 'left' : 'written';
  }
  if (carried.kind === 'carve-out') {
    const { row } = carried;
    attempt.carvedAt = carried.slot;
    const standalone = await host.detachOccurrence({
      calendar_id: target.calendar_id,
      series: carried.seriesId,
      occurrence: carried.slot,
      event: {
        calendar_id: target.calendar_id,
        title: row.title,
        description: row.description,
        location: row.location,
        start: row.start,
        end: row.end,
        all_day: row.all_day,
        recurrence: null,
        ...carried.zones,
        ...keepsItsOwn(current),
        may_wait: true,
      },
    });
    run.saved.push(standalone);
    run.created.push(memberOf(standalone));
    sayZones(run, target, { ...said, written: true });
    sayKept(run, standalone);
    return 'written';
  }
  attempt.sent = true;
  const saved = await save(
    run,
    target,
    { ...carried.row, ...carried.zones, send_invitations: false },
    carried.kind === 'single' ? current : carried.from,
  );
  sayZones(run, target, { ...said, written: true });
  sayKept(run, saved);
  // Exchange may hand an occurrence back as a single of its own (79b). An id that names
  // its series is no row a group can hold.
  if (carried.kind === 'in-place' && seriesIdOf(saved) === saved.id) {
    run.created.push(memberOf(saved));
  }
  return 'written';
}

/** "Diesen und alle folgenden": the copy from its own cut on. */
async function fromCutOn(
  run: Running,
  target: CarryTarget,
  current: Copy,
  cutoffIso: string,
  attempt: Attempt,
): Promise<CopyResult> {
  const { host, request } = run;
  const { before, after, plan, future, zoneMove, language, t } = request;
  const key = carryTargetKey(target);
  const calendar = nameOf(run, target);
  // From its provider: the split is held against the series, not against its changed
  // occurrences.
  const whole = current.recurrence?.rrule
    ? await readWhole(current, true, host, target.calendar_id)
    : null;
  const rows = whole?.rows ?? [];
  const carried = futureCarryFor<Copy>({
    copy: current,
    cutoffIso,
    rows,
    calendar: calendarOf(run, target),
    before,
    after,
    changed: plan.changed,
    repeats: future?.repeats ?? true,
    zoneMove,
    today: run.today,
    device: run.device,
  });
  if (carried.kind === 'none') {
    if (carried.reason === 'no_occurrence') {
      // It moved ahead of the cut with the earlier write, whose answer was lost.
      if (run.lostWrites.has(key)) {
        await joinsNewRows(run, target, current.id, current);
        return 'written';
      }
      run.zoneLines.push(t('dialogs.eventGroupCarry.noOccurrenceFrom', { calendar }));
      return 'left';
    }
    if (carried.reason === 'rule_cannot_move') {
      const reason = t(`dialogs.moveScope.refusal.${carried.rule}`);
      run.zoneLines.push(t('dialogs.eventGroupCarry.shiftRefusedStays', { calendar, reason }));
      return 'left';
    }
    return 'unreadable';
  }
  const said = {
    verdict: carried.verdict,
    offered: future?.verdicts[key] ?? null,
    copy: current,
    written: true,
  };
  if (carried.kind !== 'split') {
    // A single is its own tail, and a series with nothing ahead of its cut is rewritten
    // where it stands (decision 118).
    const whole = carried.kind === 'whole';
    attempt.askable = whole;
    attempt.sent = true;
    const saved = await save(
      run,
      target,
      {
        ...carried.row,
        ...(carried.kind === 'single' ? carried.zones : {}),
        ...(carried.kind === 'whole' && carried.shiftMinutes !== 0
          ? { occurrence_shift_minutes: carried.shiftMinutes }
          : {}),
        ...(whole && attempt.agreed ? { accepts_exception_loss: true } : {}),
        send_invitations: false,
      },
      current,
    );
    attempt.askable = false;
    sayZones(run, target, said);
    if (whole) sayBack(run, target, saved);
    await joinsNewRows(run, target, seriesIdAfterSave(target, saved), carried.row);
    return 'written';
  }
  const { row, changed, lost } = carried;
  if (lost > (future?.lost[key] ?? 0) && !attempt.agreed) return { loses: lost };
  const inSteps = createsInSteps(calendarOf(run, target), row.recurrence, changed);
  const split = await host.wait(inSteps, () =>
    host.splitSeries({
      opened: current,
      head_rule: carried.plan.headRule,
      cut_at: carried.cut,
      // The guests heard of the change from the event it was made on.
      tells: false,
      tail: {
        calendar_id: target.calendar_id,
        title: row.title,
        description: row.description,
        location: row.location,
        start: row.start,
        end: row.end,
        all_day: row.all_day,
        recurrence: row.recurrence,
        tzid: row.tzid,
        end_tzid: row.end_tzid,
        ...keepsItsOwn(current),
        ...changedOccurrencesOf(changed),
        may_wait: true,
      },
      kept: whole?.kept,
    }),
  );
  if (split.cut === 'taken_back') throw split.failure;
  const doubt = carriedSplitDoubt(split, { calendar, cutoffIso: carried.cut, language }, t);
  if (doubt) run.unsure.push(doubt);
  // Its new part may stand: said, and never offered again.
  if (split.cut === 'tail_unsure' || split.cut === 'twice') return 'left';
  sayZones(run, target, said);
  if (split.cut === 'done') {
    sayBack(run, target, split.head);
    run.saved.push(waitsIn(split) ?? split.tail);
  }
  run.created.push(memberOf(split.tail));
  return 'written';
}

/** The series' zone (stage 13), and the texts changed with it. */
async function seriesZone(
  run: Running,
  target: CarryTarget,
  current: Copy,
  move: ZoneMove,
  attempt: Attempt,
): Promise<CopyResult> {
  const { after, plan, zonesTo, t } = run.request;
  const verdict = zoneVerdictFor(move, current, calendarOf(run, target), run.today);
  const texts = textFields(plan.changed);
  if (verdict.outcome === 'changed') {
    attempt.askable = true;
    const saved = await save(
      run,
      target,
      {
        ...carryOnto(current, after, texts),
        start: verdict.start,
        end: verdict.end,
        recurrence: {
          ...(current.recurrence ?? { exceptions: [] }),
          rrule: verdict.rrule,
          exceptions: verdict.exceptions,
        },
        tzid: verdict.tzid,
        end_tzid: verdict.end_tzid,
        ...(verdict.shiftMinutes !== 0 ? { occurrence_shift_minutes: verdict.shiftMinutes } : {}),
        ...(attempt.agreed ? { accepts_exception_loss: true } : {}),
        send_invitations: false,
      },
      current,
    );
    attempt.askable = false;
    sayBack(run, target, saved);
    return 'written';
  }
  const stays = verdict.outcome === 'refused' && verdict.reason !== 'not_a_series';
  const calendar = nameOf(run, target);
  const reason = stays ? zoneRefusalText(verdict as ZoneSeriesRefused, zonesTo, t) : '';
  if (texts.length === 0) {
    if (stays) {
      run.zoneLines.push(t('dialogs.eventGroupCarry.notChangedReason', { calendar, reason }));
    }
    // On a retry, standing on the zone means that the earlier write arrived.
    return verdict.outcome === 'unchanged' && run.retried ? 'written' : 'left';
  }
  const saved = await save(run, target, carryOnto(current, after, texts), current);
  sayBack(run, target, saved);
  if (stays) {
    run.zoneLines.push(t('dialogs.eventGroupCarry.changedWithoutZone', { calendar, reason }));
  }
  return 'written';
}

/** The whole copy, a single or a series. */
async function wholeCopy(
  run: Running,
  target: CarryTarget,
  current: Copy,
  attempt: Attempt,
): Promise<CopyResult> {
  const { host, request, device } = run;
  const { after, plan, copyZones } = request;
  const calendar = calendarOf(run, target);
  const verdict: CopyZones | null =
    copyZones && device
      ? copyZonesVerdict(copyZones.question, current, after, plan.changed, calendar, device)
      : null;
  const carried = verdict
    ? copyZonesCarry(verdict, plan.changed, after)
    : { fields: plan.changed, zones: null };
  const said = verdict && {
    verdict,
    offered: copyZones?.verdicts[carryTargetKey(target)] ?? null,
    copy: current,
  };
  if (said && carried.fields.length === 0 && carried.zones === null) {
    // On a retry, standing on the zones means that the earlier write arrived.
    if (said.verdict.outcome === 'unchanged') return run.retried ? 'written' : 'left';
    sayZones(run, target, { ...said, written: false });
    return 'left';
  }
  const next = carryOnto(current, after, carried.fields);
  // A series whose start moved, or that switched between all-day and a time of day, moves
  // its rule as the changed one did (198).
  const moves =
    Boolean(current.recurrence?.rrule) &&
    (Date.parse(next.start) !== Date.parse(current.start) || next.all_day !== current.all_day);
  const whole = moves
    ? planSeriesSplit(
        current,
        current.start,
        (await readSeriesRows(current, host.getSeriesRows)).rows,
      )
    : null;
  const series =
    whole?.kind === 'whole'
      ? tailSeriesFor({
          master: current,
          cutoffIso: current.start,
          plan: whole,
          tail: { start: next.start, all_day: next.all_day },
          opened: current.start,
          whole: true,
          endsByDate: endsByDateOf(calendar),
          calendar: calendarZoneFacts(calendar),
          ...(carried.zones ? { zone: carried.zones.tzid } : {}),
        })
      : {};
  attempt.askable = true;
  const saved = await save(
    run,
    target,
    {
      ...next,
      ...series,
      ...(carried.zones ?? {}),
      ...(attempt.agreed ? { accepts_exception_loss: true } : {}),
    },
    current,
  );
  attempt.askable = false;
  sayBack(run, target, saved);
  if (said) sayZones(run, target, { ...said, written: true });
  return 'written';
}

function writeCopy(
  run: Running,
  target: CarryTarget,
  current: Copy,
  attempt: Attempt,
): Promise<CopyResult> {
  const { scope, occurrence, zoneOffered, zoneMove } = run.request;
  if (scope === 'occurrence' && occurrence) {
    return toOccurrence(run, target, current, occurrence, attempt);
  }
  if (scope === 'future' && occurrence) {
    return fromCutOn(run, target, current, occurrence, attempt);
  }
  if (zoneOffered && zoneMove) return seriesZone(run, target, current, zoneMove, attempt);
  return wholeCopy(run, target, current, attempt);
}

/**
 * Ties the rows written anew together: they are copies of each other as the ones they
 * came from were, and without this an edit of one occurrence would undo the group from
 * there on. Whether it worked; it is a local step, done even where nobody looks any more.
 */
async function tieTogether(
  host: CarryHost,
  { groupId, successor }: CarryRequest,
  created: readonly NewGroupMember[],
): Promise<boolean> {
  const members = [...(successor ? [successor] : []), ...created];
  if (members.length < 2) return true;
  try {
    if (successor) {
      // An anchor rewritten where it stands (decision 118) is still in the old group, and
      // would pull the new rows in there. Asked: on a retry it may have left already.
      const [current] = await host.eventGroupsForEvents([successor]);
      if (current?.id === groupId) {
        await host.ungroupEvent(successor.calendar_id, successor.event_id, true);
      }
    }
    await host.groupEvents(members);
    return true;
  } catch {
    return false;
  }
}

/**
 * One pass: writes the copies still outstanding (`request.targets` before the first one),
 * or `only` some of them, the ones a question was about; the others stay outstanding.
 *
 * `consent` names the copies whose series may lose occurrences (`carryTargetKey`);
 * `earlier` is what the pass that asked did not get to say.
 */
export async function carryPass(
  host: CarryHost,
  request: CarryRequest,
  soFar: CarriedSoFar,
  {
    only,
    consent,
    earlier = '',
  }: { only?: readonly CarryTarget[]; consent?: ReadonlySet<string>; earlier?: string } = {},
): Promise<CarryPass> {
  const { scope, t } = request;
  const list = only ?? soFar.pending ?? request.targets;
  const writing = new Set(list.map(carryTargetKey));
  const outstanding = (soFar.pending ?? []).filter((copy) => !writing.has(carryTargetKey(copy)));
  const run: Running = {
    host,
    request,
    retried: soFar.pending !== null,
    lostWrites: new Set(soFar.lostWrites),
    today: new Date().toISOString(),
    device:
      request.copyZones || scope === 'occurrence' || scope === 'future'
        ? deviceZoneFacts(deviceZoneName(), [])
        : undefined,
    created: [...soFar.created],
    saved: [],
    unsure: [],
    zoneLines: [],
  };
  const asked: CarryPass['asked'] = [];
  const locked: CarryTarget[] = [];
  let { done } = soFar;
  let lastFailure = '';
  const fails = (target: CarryTarget, sentence: string) => {
    outstanding.push(target);
    lastFailure = sentence;
    host.failed(sentence);
  };

  const release = host.hold();
  try {
    for (const target of list) {
      if (!host.stillOpen()) break;
      const key = carryTargetKey(target);
      const attempt: Attempt = {
        agreed: consent?.has(key) ?? false,
        askable: false,
        sent: false,
        carvedAt: null,
      };
      try {
        const current = await host.getEventById(target.event_id, target.calendar_id);
        if (current == null) {
          outstanding.push(target);
          continue;
        }
        if (invitationLocked(calendarOf(run, target), current)) {
          outstanding.push(target);
          locked.push(target);
          continue;
        }
        const result = await writeCopy(run, target, current as Copy, attempt);
        if (result === 'written') done += 1;
        else if (result === 'unreadable') {
          fails(target, t('dialogs.eventGroupCarry.unreadable', { calendar: nameOf(run, target) }));
        } else if (result !== 'left') {
          const said = { calendar: nameOf(run, target), count: result.loses };
          outstanding.push(target);
          asked.push({ target, lost: t('dialogs.eventGroupCarry.changedLost', said) });
        }
      } catch (err) {
        const calendar = nameOf(run, target);
        const mayStand = !writeNeverLanded(err);
        if (attempt.sent && mayStand) run.lostWrites.add(key);
        if (attempt.carvedAt && mayStand) {
          // Offered again, it would be written twice.
          run.unsure.push(
            t('dialogs.eventGroupCarry.standaloneMayStand', {
              calendar,
              date: cutoffDay(attempt.carvedAt, request.language),
              reason: eventWriteFailureReason(err, t),
            }),
          );
          continue;
        }
        const loss = exceptionsLossOf(err);
        if (loss && attempt.askable && !attempt.agreed) {
          const { what, lost } = exceptionsLossSentences(loss, t);
          outstanding.push(target);
          asked.push({ target, lost: `${calendar}: ${what} ${lost}` });
          continue;
        }
        if (err instanceof SeriesNotLoadedError) {
          fails(target, t('dialogs.eventGroupCarry.unreadable', { calendar }));
          continue;
        }
        fails(
          target,
          err instanceof TailShiftRefusedError
            ? t('dialogs.eventGroupCarry.shiftRefused', {
                calendar,
                reason: t(`dialogs.moveScope.refusal.${err.reason}`),
              })
            : eventWriteErrorMessage(err, t),
        );
      }
    }
  } finally {
    await release();
  }
  const tied = await tieTogether(host, request, run.created);

  const doubts = [...soFar.doubts, ...run.unsure];
  const zoneNotes = [...soFar.zoneNotes, ...run.zoneLines];
  let kind: CarryOutcome['kind'] | null = null;
  let sentence = t('dialogs.eventGroupCarry.done', { count: done });
  if (outstanding.length > 0) {
    kind = 'partly';
    sentence = t('dialogs.eventGroupCarry.partly', {
      done,
      failed: outstanding.map((copy) => nameOf(run, copy)).join(', '),
    });
  } else if (!tied) {
    kind = 'regroup';
    sentence = t('dialogs.eventGroupCarry.regroupFailed', { count: done });
  } else if (doubts.length > 0 || zoneNotes.length > 0) {
    kind = 'written';
  }
  // Of this pass only: what an earlier one kept may have arrived meanwhile.
  const waiting = (await host.withWaiting('', run.saved, t, { many: done > 1 })).trim();
  const notes = [
    waiting,
    ...locked.map((copy) =>
      t('dialogs.eventGroupCarry.skippedInvitation', { calendar: nameOf(run, copy) }),
    ),
    ...run.zoneLines,
    ...run.unsure,
  ];
  const after = (parts: readonly string[]) =>
    earlier + parts.filter((part) => part !== '').map((part) => ` ${part}`).join('');
  return {
    soFar: {
      done,
      pending: outstanding,
      created: run.created,
      doubts,
      zoneNotes,
      foreign: [
        ...soFar.foreign.filter((copy) => !writing.has(carryTargetKey(copy))),
        ...locked,
      ],
      lostWrites: run.lostWrites,
    },
    outcome: kind && { kind, sentence: [sentence, waiting].filter(Boolean).join(' ') },
    asked,
    sentence,
    tail: after(notes),
    rest: after([lastFailure, ...notes]),
    closed: [waiting, ...run.zoneLines, ...run.unsure].filter(Boolean).join(' '),
  };
}
