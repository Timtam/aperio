import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import {
  carryOnto,
  futureCarryFor,
  invitationLocked,
  occurrenceCarryFor,
  occurrenceWrites,
  organizerOf,
  inviteWayOf,
  planCarry,
  planSeriesSplit,
  tailSeriesFor,
  endsByDateOf,
  TailShiftRefusedError,
  cutoffDay,
  readSeriesRows,
  seriesMaybeShownTwice,
  seriesTailMayStand,
  createsInSteps,
  colourOf,
  writeSeriesSplit,
  type CarryableFields,
  type CarryScope,
  type EventGroup,
  eventWriteErrorMessage,
  eventWriteFailureReason,
  writeNeverLanded,
  deletionsNotRestoredSentence,
  exceptionsLossOf,
  exceptionsLossSentences,
  type ExceptionsLoss,
  carvedOccurrenceKeptSentence,
  removeOriginalAfterCopy,
  seriesIdAfterSave,
  seriesIdOf,
  textFields,
  calendarZoneFacts,
  carryTargetKey,
  carryOfferFor,
  carryOfferText,
  copyZonesCarry,
  copyZonesReport,
  copyZonesVerdict,
  deviceZoneFacts,
  deviceZoneName,
  zoneRefusalText,
  zoneVerdictFor,
  carryZonesNamed,
  type CopyZonesAsked,
  type FutureCopiesAsked,
  type OccurrenceCopiesAsked,
  type ZoneCarry,
  type ZoneMove,
  type ZoneSeriesRefused,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import {
  addEventExdate,
  createEvent,
  deleteEventById,
  eventGroupsForEvents,
  getEventById,
  getSeriesRows,
  groupEvents,
  settleEvent,
  ungroupEvent,
  updateEvent,
  type NewGroupMember,
} from '../api/client';
import type { CalendarEvent } from '../api/types';
import { useCalendarStore } from '../state/calendarStoreContext';
import { ConfirmDialog } from './ConfirmDialog';
import { Modal } from './Modal';
import { useStepWriteWait } from './useStepWriteWait';

/**
 * "Carry this change to the other copies?" (`DESIGN-event-groups.md`, Stufe 2).
 *
 * Asked AFTER the edit is saved, never before. The user's change is safe
 * whatever they answer here, and a dialog that can only add work is a dialog
 * they may cancel without losing anything — which is also why it is a plain
 * question rather than a scope built into Save.
 *
 * It says what it will do before doing it, and what it did afterwards,
 * including the copies it could not touch. A colleague's calendar is read-only,
 * and skipping it quietly is how a group ends up meaning two different times.
 */
/** One copy the carry may write, as `planCarry` describes it. */
type CarryTarget = ReturnType<typeof planCarry>['targets'][number];

/** How the last attempt ended, when it did not simply succeed. */
type CarryOutcome =
  /** Some copies could not be written. */
  | { kind: 'partly'; done: number; failed: CarryTarget[] }
  /** Every copy was written, but the new rows are not tied together yet. */
  | { kind: 'regroup'; done: number }
  /** No copy is left to offer again, and some series may show twice: a copy
   *  written while its old series may still run through the cut (decision
   *  145), or one whose new part could not be deleted again after its cut
   *  was refused. Said, and left on screen, with nothing to try again. */
  | { kind: 'written'; done: number };

export interface EventGroupCarryDialogProps {
  isOpen: boolean;
  onClose: () => void;
  group: EventGroup;
  /** The copy that was edited — already saved, and left alone here. */
  anchor: { calendar_id: string; event_id: string };
  before: CarryableFields;
  after: CarryableFields;
  /** Which occurrences this carry is about.
   *
   *  `series` updates each copy's row. `occurrence` writes the edit into the
   *  copy's own matching occurrence (3.9b): inside its series where its
   *  calendar keeps a changed occurrence, else carved out at its slot; a
   *  single copy near it as that single — anything else would move every
   *  occurrence of a copy because one of them was edited. */
  scope?: CarryScope;
  /** The occurrence's original instant, for `scope: 'occurrence'`. */
  occurrence?: string | null;
  /**
   * The row the anchor's edit left behind, when the edit made one.
   *
   * An occurrence edit carves a standalone event out of the series; a "this
   * and all following" edit cuts the series in two. Either way the anchor's
   * new row is OUTSIDE the group, and so is every copy this dialog creates —
   * from that point on the appointment would be read out four times again,
   * having just been made one. So the new rows are grouped with each other
   * once the carry is done, and this is the anchor's half of that.
   */
  successor?: NewGroupMember | null;
  /**
   * A whole-series save that moved the series onto another zone (stage 13,
   * 143a), and each copy's verdict as read before the offer opened, keyed by
   * `carryTargetKey`. With both, and the zone among the changes, the offer
   * leaves out the copies already right, says how far the others move, and
   * names the ones that cannot take the zone (146a); the carry asks each
   * copy again as it writes it. For "Diesen und alle folgenden" the zone
   * picked for the tail (K8, 3.9d-2) comes without verdicts: `future` holds
   * what it does to each copy.
   */
  zoneMove?: ZoneMove | null;
  zoneVerdicts?: Record<string, ZoneCarry> | null;
  /**
   * A save that changed the event's own zones or gave it times of day
   * (3.9a: E12, E7, T10), and each copy's verdict on them as read before the
   * offer opened, with the question they were asked with. The offer leaves
   * out the copies already on them and names the ones that do not get them
   * (146a, K4, K12); the carry asks each copy again as it writes it.
   */
  copyZones?: CopyZonesAsked | null;
  /**
   * "Nur diesen Termin" (3.9b): what it does to each copy as read before
   * the offer opened, keyed by `carryTargetKey`, and whether the changed
   * occurrence's series is all-day. The offer names a copy with no
   * occurrence there once (K11) and writes the rest; the carry asks each
   * copy again as it writes it.
   */
  occurrences?: OccurrenceCopiesAsked | null;
  /**
   * "Diesen und alle folgenden" (3.9d): what it does to each copy from its
   * cut as read before the offer opened, keyed by `carryTargetKey`, and
   * whether the tail still repeats. The offer names a copy with no
   * occurrence from the cut, or whose rule cannot move, once and cuts the
   * rest; the carry asks each copy again as it writes it.
   */
  future?: FutureCopiesAsked | null;
  onChanged?: () => void;
}

export function EventGroupCarryDialog({
  isOpen,
  onClose,
  group,
  anchor,
  before,
  after,
  scope = 'series',
  occurrence,
  successor,
  zoneMove = null,
  zoneVerdicts = null,
  copyZones = null,
  occurrences = null,
  future = null,
  onChanged,
}: EventGroupCarryDialogProps) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const { calendars } = useCalendarStore();
  // The "please wait" dialog while a copy's new series is created in steps
  // (decisions 227, 265): opened at the first copy that needs it, and held
  // until the pass is done.
  const { waitDialog, wait, hold } = useStepWriteWait();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /**
   * What the last attempt achieved, once some of it failed.
   *
   * A partial carry is the one outcome the user MUST act on — the group now
   * means two different things — and it used to be reported by an
   * announcement while the dialog closed underneath it. A screen reader
   * speaks that once, into a view that has just changed; a sighted user gets
   * nothing at all. So the dialog stays open and says it, and the button
   * turns into a retry over exactly what is left.
   */
  const [outcome, setOutcome] = useState<CarryOutcome | null>(null);
  const [pending, setPending] = useState<CarryTarget[] | null>(null);
  /** The rows written so far, kept across a retry so the regrouping at the end
   *  ties ALL of them together and not just the last pass's. */
  const [createdRows, setCreatedRows] = useState<NewGroupMember[]>([]);
  /** What a pass said about copies whose series may now show twice, kept
   *  across a retry: they are written and not offered again, so this is the
   *  only place they are still named. */
  const [doubts, setDoubts] = useState<string[]>([]);
  /** What a pass said about copies that did not get the zone (146a), kept
   *  across a retry: such a copy is not offered again, so this is where it
   *  is still named. */
  const [zoneNotes, setZoneNotes] = useState<string[]>([]);
  /**
   * Copies whose series would lose occurrences the user changed or deleted
   * on their own (decisions 243-253), asked about once, after every other
   * copy is written (decision 251). Yes writes only these again, with the
   * consent; Cancel leaves them among the ones not changed. `said` is what the
   * pass that asked would have announced, said on Cancel; `rest` is what of
   * it the pass of the yes says along: why the copies it does not write again
   * were not changed, and the asking pass's doubts.
   */
  const [lossAsk, setLossAsk] = useState<{
    asked: { target: CarryTarget; loss: ExceptionsLoss }[];
    said: string;
    rest: string;
  } | null>(null);
  /** Whether the question was answered with yes: the confirm dialog closes
   *  after its yes as after Cancel, and only Cancel says the pass's report. */
  const lossYes = useRef(false);
  const closeRef = useRef<HTMLButtonElement>(null);
  /** The copies whose occurrence or single went out on an earlier pass and
   *  whose answer was lost (3.9b), by `targetKey`: one of them with no
   *  occurrence there on a retry moved with that write, and counts as
   *  written. Any other is named as having none (K11). */
  const lostWrites = useRef(new Set<string>());
  const outcomeRef = useRef<HTMLParagraphElement>(null);
  /**
   * Whether this dialog is still the one on screen.
   *
   * The carry is a loop of provider round trips and the dialog stays closable
   * throughout (Escape, the backdrop, "Leave the others"). Without this it went
   * on writing copy after copy into a dialog the user had dismissed, and its
   * closing `onClose()` popped whatever they had opened since. The writes
   * already issued cannot be recalled; the remaining ones stop.
   */
  const open = useRef(isOpen);
  useEffect(() => {
    open.current = isOpen;
    // Gone from the screen: the dialog host unmounts it without ever passing
    // `isOpen` false.
    return () => {
      open.current = false;
    };
  }, [isOpen]);
  const messageId = useId();

  const calendarName = useCallback(
    (id: string) => calendars.find((c) => c.id === id)?.name ?? id,
    [calendars],
  );

  const plan = useMemo(
    () =>
      planCarry(
        group,
        anchor,
        before,
        after,
        (id) => {
          const cal = calendars.find((c) => c.id === id);
          // Unknown means a calendar this device no longer holds — treat it as
          // unwritable rather than trying and failing halfway through.
          return cal != null && !cal.read_only;
        },
        (calendarId, eventId) =>
          group.members.find(
            (m) => m.calendar_id === calendarId && m.event_id === eventId,
          )?.title ?? eventId,
      ),
    [group, anchor, before, after, calendars],
  );

  useEffect(() => {
    if (!isOpen) return;
    setError(null);
    setOutcome(null);
    setPending(null);
    lostWrites.current = new Set();
    setCreatedRows([]);
    setDoubts([]);
    setZoneNotes([]);
    setLossAsk(null);
    queueMicrotask(() => closeRef.current?.focus());
  }, [isOpen]);

  // The outcome note takes focus once React has actually rendered it. Focusing
  // it from inside `carry` could not work: the note does not exist yet at that
  // point, so the call found nothing and the report went unread.
  // While the question about lost occurrences is open, it has the focus; the
  // note takes it once the question is answered with Cancel — after the
  // question's dialog gave the focus back, a microtask on. A yes starts a
  // pass, whose own note takes it when that pass ends.
  useEffect(() => {
    if (outcome && !lossAsk && !busy) queueMicrotask(() => outcomeRef.current?.focus());
  }, [outcome, lossAsk, busy]);

  // A series' zone carried to its copies (stage 13), or the event's own
  // zones (3.9a), its occurrence's (3.9c) or its tail's (3.9d): the offer
  // from each copy's verdict as read before the dialog opened.
  const { zonesTo, ownClock } = useMemo(
    () => carryZonesNamed({ zoneMove, copyZones, occurrences, future, after }),
    [zoneMove, copyZones, occurrences, future, after],
  );
  const offer = useMemo(
    () =>
      carryOfferFor({
        plan,
        scope,
        after,
        zoneMoved: zoneMove !== null,
        zoneVerdicts,
        copyZones,
        occurrences,
        future,
      }),
    [plan, scope, after, zoneMove, zoneVerdicts, copyZones, occurrences, future],
  );
  /** The offer's message, the question, then how far the copies move, how
   *  many do not get the zone, how many have no occurrence there and how
   *  many have a rule that cannot move (one element, so the dialog's
   *  description says all of it); and why each
   *  copy that does not get the change or the zone does not, as the offer
   *  says it before the carry. One text for both surfaces
   *  (`carryOfferText`). */
  const { offerMessage, zoneReasons } = useMemo(
    () =>
      carryOfferText({
        plan,
        offer,
        zonesTo,
        // A single's or an occurrence's edge without a zone is on the
        // device's clock (E10).
        ownClock,
        calendarName,
        t,
      }),
    [plan, offer, zonesTo, ownClock, calendarName, t],
  );

  // After a partial carry, only what is still outstanding.
  const targets = pending ?? offer?.targets ?? plan.targets;
  /** No copy can take the change (stage 13): the offer can only close. */
  const nothingToCarry = !outcome && offer !== null && offer.nothingToCarry;
  // A regroup that failed is retried on its own — there are no copies left to
  // write, and the button must not look like it does nothing.
  const canRetry = targets.length > 0 || outcome?.kind === 'regroup';

  /**
   * `only`: the copies to write this pass, the ones the question was about;
   * `consent`: the copies whose series' write carries the user's yes;
   * `earlier`: what the pass that asked did not get to say, said with this
   * pass's report. Every other outstanding copy stays outstanding.
   */
  const carry = async (
    only?: CarryTarget[],
    consent?: ReadonlySet<string>,
    earlier = '',
  ) => {
    if (busy) return;
    setBusy(true);
    // The failure on screen belongs to a copy a pass of the yes does not
    // write again: it stays.
    if (!only) setError(null);
    const list = only ?? targets;
    const kept = only
      ? (pending ?? []).filter((target) => !only.some((o) => sameTarget(o, target)))
      : [];
    const failed: CarryTarget[] = [];
    // Copies whose series would lose occurrences: asked about after the loop.
    const asked: { target: CarryTarget; loss: ExceptionsLoss }[] = [];
    // Copies whose series may now show twice from the cut, said in words.
    const unsure: string[] = [];
    // A copy whose series got deleted occurrences back that could not be
    // deleted again (decision 253): saved, and said with this pass's doubts,
    // by its calendar.
    const noteBack = (saved: CalendarEvent, calendarId: string) => {
      const sentence = deletionsNotRestoredSentence(
        saved.deletions_not_restored,
        saved.title,
        i18n.language,
        t,
      );
      if (sentence) unsure.push(`${calendarName(calendarId)}: ${sentence}`);
    };
    // Copies somebody else organizes: among the ones that did not change, and
    // the report says why (77a).
    const lockedOut: CarryTarget[] = [];
    // Copies that did not get the zone, with their reason (146a): written
    // without it, or not changed; the copies with no occurrence there, for
    // "Nur diesen Termin" (K11), or none from the cut on; and, for "Diesen
    // und alle folgenden", the copies whose rule cannot move (193), left as
    // they are. Named in the report, never retried.
    const zoneLines: string[] = [];
    // The day this pass asks each copy on, for the rule groups (120a).
    const today = new Date().toISOString();
    // This device, for a single turning timed (K12), built once per pass.
    const device =
      copyZones || scope === 'occurrence' || scope === 'future'
        ? deviceZoneFacts(deviceZoneName(), [])
        : null;
    // The last failure shown, which a question asked after the loop would
    // otherwise cut off: said again with the report the question holds.
    let lastError = '';
    // The rows created so far, to be joined into a group of their own — the
    // earlier passes' included, so a retry ties the whole set together.
    const created: NewGroupMember[] = [...createdRows];
    let done = outcome?.done ?? 0;
    const releaseWait = hold();
    try {
      for (const target of list) {
        // The user closed it. Stop writing copies into a dialog that is gone;
        // what the ones written left is still tied together and said below.
        if (!open.current) break;
        // The question's yes, for this copy's series (decision 251).
        const agreed = consent?.has(targetKey(target)) ?? false;
        // Only a write of the copy's whole series asks; a split's cut says the
        // sentence, as in the editor (a yes would write its new series again).
        let askable = false;
        // Where this copy's series is split, once it is: a failure after that
        // names the day.
        let splitAt: string | null = null;
        // Whether part of this copy's carry stands already (its standalone):
        // a failure after that is never "not changed".
        let landed = false;
        // Whether its standalone went out: one whose answer was lost may
        // stand (review round 17 of #128); and the slot it stands at, the
        // copy's own (3.9b).
        let standaloneSent = false;
        let carvedAt: string | null = null;
        // Whether its occurrence or single went out where it stands (3.9b).
        let updateSent = false;
        // Whether its new series went out, and whether its create answered:
        // one whose answer was lost may stand (review round 18 of #128).
        let tailSent = false;
        let tailMade = false;
        try {
          const current = await getEventById(target.event_id, target.calendar_id);
          if (current == null) {
            // The copy is gone from under us. Reported, not silently counted.
            failed.push(target);
            continue;
          }
          // A copy on a calendar that takes only its attendee's own changes is
          // not written: the provider would refuse it, and half a carry is the
          // state this dialog exists to prevent.
          if (
            invitationLocked(
              calendars.find((c) => c.id === target.calendar_id),
              current,
            )
          ) {
            failed.push(target);
            lockedOut.push(target);
            continue;
          }
          if (scope === 'occurrence' && occurrence) {
            // What the edit did to the anchor's occurrence, done to the one
            // that stands for it in this copy (3.9b, K9 to K11): inside its
            // series where its calendar keeps a changed occurrence, else
            // carved out at ITS slot; a single copy near it as the single it
            // is; nothing where its series has none there. Updating the
            // copy's row instead would move EVERY occurrence of it because
            // one of them was edited — the outcome the scope prompt exists to
            // prevent.
            const rows = (await readSeriesRows(current, getSeriesRows)).rows;
            const carried = occurrenceCarryFor({
              copy: current as CalendarEvent & CarryableFields,
              slot: occurrence,
              slotAllDay: occurrences?.slotAllDay ?? before.all_day,
              rows: rows as (CalendarEvent & CarryableFields)[],
              calendar: calendars.find((c) => c.id === target.calendar_id),
              before,
              after,
              changed: plan.changed,
              device: device ?? undefined,
            });
            if (carried.kind === 'none') {
              if (carried.reason === 'no_occurrence' && lostWrites.current.has(targetKey(target))) {
                // Its earlier write went out and its answer was lost: it
                // landed after all (a single moved with the occurrence), and
                // the copy counts as written.
                done += 1;
              } else if (carried.reason === 'no_occurrence') {
                // Nothing there stands for it (K11): named once, never
                // offered again, and not counted as written.
                zoneLines.push(
                  t('dialogs.eventGroupCarry.noOccurrence', {
                    calendar: calendarName(target.calendar_id),
                  }),
                );
              } else {
                // Its occurrence names no instant: nothing is written at one
                // nobody chose. Named like a failure, and offered again.
                failed.push(target);
                lastError = t('dialogs.eventGroupCarry.unreadable', {
                  calendar: calendarName(target.calendar_id),
                });
                setError(lastError);
              }
              continue;
            }
            // The core's verdict on the changed occurrence's zones for this
            // copy, as the offer had it (3.9c).
            const offered = occurrences?.verdicts[carryTargetKey(target)] ?? null;
            if (!occurrenceWrites(carried.verdict, plan.changed)) {
              // Only the zones changed, and its occurrence stands on them
              // already or cannot take them (E11): nothing is written, and
              // nothing carved out to keep it as it is. Already on them on a
              // retry: its earlier write landed after all, and it counts as
              // written. Refused: named, never retried.
              const line = copyZonesReport({
                verdict: carried.verdict,
                offered,
                copy: carried.row,
                written: false,
                calendar: calendarName(target.calendar_id),
                changed: plan.changed,
                after,
                zonesTo,
                t,
              });
              if (line) zoneLines.push(line);
              else if (pending !== null) done += 1;
              continue;
            }
            // Written without the zones, or on its calendar's default zone
            // where it got times of day (K12): said, by its calendar, once
            // its write stands.
            const sayZones = () => {
              const line = copyZonesReport({
                verdict: carried.verdict,
                offered,
                copy: carried.row,
                written: true,
                calendar: calendarName(target.calendar_id),
                changed: plan.changed,
                after,
                zonesTo,
                t,
              });
              if (line) zoneLines.push(line);
            };
            if (carried.kind === 'carve-out') {
              // The standalone first, then the skip, as the move and the
              // editors do: a create that fails leaves the copy whole, and a
              // skip that fails after it is a later step (decision 277).
              await settleEvent(carried.seriesId, target.calendar_id);
              carvedAt = carried.slot;
              standaloneSent = true;
              const standalone = await createEvent({
                calendar_id: target.calendar_id,
                title: carried.row.title,
                description: carried.row.description,
                location: carried.row.location,
                start: carried.row.start,
                end: carried.row.end,
                all_day: carried.row.all_day,
                recurrence: null,
                // The zones of the occurrence it stands for (E6, T9).
                ...carried.zones,
                // The copy keeps its own: what travels is what the
                // appointment IS.
                ...colourOf(current),
                reminders: current.reminders,
                sound: null,
                attendees: current.attendees,
                send_invitations: false,
                ...organizerOf(current),
                ...inviteWayOf(current),
              });
              created.push({
                calendar_id: standalone.calendar_id,
                event_id: standalone.id,
                title: standalone.title,
                starts_at: standalone.start,
              });
              landed = true;
              // Said once it stands: a skip that fails after it still
              // leaves it written on these zones.
              sayZones();
              const removed = await removeOriginalAfterCopy('skip', () =>
                addEventExdate(carried.seriesId, carried.slot, target.calendar_id),
              );
              if (!removed) {
                // A busy provider kept the copy's occurrence in its series:
                // said, and counted as written — its standalone stands and
                // joins the new rows — so it is not offered again, which
                // would make a second standalone.
                unsure.push(
                  carvedOccurrenceKeptSentence(
                    standalone.title,
                    target.calendar_id,
                    target.calendar_id,
                    calendarName,
                    t,
                  ),
                );
              }
            } else {
              // Written where it stands: its occurrence inside its series
              // (an id of its own, `recurrence: null`), or the single it is
              // (K10), by its own id. A retry writes it again by that id.
              updateSent = true;
              const saved = await updateEvent(
                { ...carried.row, ...carried.zones, send_invitations: false },
                target.calendar_id,
              );
              sayZones();
              // Exchange may hand an occurrence written this way back as a
              // single of its own, out of its series: it joins the new rows
              // (79b). An id that still names its series never does — no
              // group lookup resolves it — nor does a single copy, a member
              // of this group already.
              if (carried.kind === 'in-place' && seriesIdOf(saved) === saved.id) {
                created.push({
                  calendar_id: saved.calendar_id,
                  event_id: saved.id,
                  title: saved.title,
                  starts_at: saved.start,
                });
              }
            }
          } else if (scope === 'future' && occurrence) {
            // What the edit did to the anchor: its series was cut in two at the
            // occurrence, and a new one took over from there. Each copy has a
            // series of its OWN, so the same cut is made in it — an update would
            // move every occurrence of the copy because one of them was edited.
            //
            // The copy's own first occurrence not over at the cutoff is the
            // point it is cut at. Usually that is the cutoff itself; a copy
            // patterned differently (fortnightly against weekly) is cut at ITS
            // next one, which is what "and all following" means over there.
            // The copy's own provider-kept occurrences, read first and once: they
            // decide where it is cut as much as how. An occurrence changed
            // elsewhere is there, one deleted as a cancelled row is not
            // (decisions 125, 141). A copy without a rule has none and is not
            // read. What it gets from its cut, and how its tail takes the
            // zones, is one answer for the offer and the carry (3.9d,
            // `futureCarryFor`).
            const rows = (await readSeriesRows(current, getSeriesRows)).rows;
            const carried = futureCarryFor({
              copy: current as CalendarEvent & CarryableFields,
              cutoffIso: occurrence,
              rows,
              calendar: calendars.find((c) => c.id === target.calendar_id),
              before,
              after,
              changed: plan.changed,
              // A tail is a series unless its save cleared the rule; without
              // the editor's word, it is taken for one.
              repeats: future?.repeats ?? true,
              // A zone picked for the tail, asked of the copy from its own
              // cut (K5, K8; a single gets your own move, K13).
              zoneMove,
              today,
              device: device ?? undefined,
            });
            if (carried.kind === 'none') {
              if (carried.reason === 'no_occurrence' && lostWrites.current.has(targetKey(target))) {
                // Its earlier write went out and its answer was lost: it
                // landed after all (a single, or a whole copy, moved with the
                // tail), and the copy counts as written. What that pass never
                // reached is done now: it leaves the group of heads and joins
                // the new rows, under the id it is read by.
                await ungroupEvent(target.calendar_id, current.id, true).catch(
                  () => undefined,
                );
                created.push({
                  calendar_id: target.calendar_id,
                  event_id: current.id,
                  title: current.title,
                  starts_at: current.start,
                });
                done += 1;
              } else if (carried.reason === 'no_occurrence') {
                // Nothing of it is left from the cut on (K11): named once,
                // never offered again, and not counted as written.
                zoneLines.push(
                  t('dialogs.eventGroupCarry.noOccurrenceFrom', {
                    calendar: calendarName(target.calendar_id),
                  }),
                );
              } else if (carried.reason === 'rule_cannot_move') {
                // Its rule cannot move with its tail's new date (decision
                // 193): named once, as the offer names it, with the copy left
                // as it is, and never offered again, where it would meet the
                // same rule.
                zoneLines.push(
                  t('dialogs.eventGroupCarry.shiftRefusedStays', {
                    calendar: calendarName(target.calendar_id),
                    reason: t(`dialogs.moveScope.refusal.${carried.rule}`),
                  }),
                );
              } else {
                // Its cut or its times name no instant: nothing is written at
                // one nobody chose. Named like a failure, and offered again.
                failed.push(target);
                lastError = t('dialogs.eventGroupCarry.unreadable', {
                  calendar: calendarName(target.calendar_id),
                });
                setError(lastError);
              }
              continue;
            }
            // Every other copy is written: one that does not get the zones is
            // still cut, so it joins the tail's group (3.8c). Written without
            // them, or on its calendar's default zone where it got times of
            // day (K12): said, by its calendar, once its write stands.
            const offered = future?.verdicts[carryTargetKey(target)] ?? null;
            const sayZones = () => {
              const line = copyZonesReport({
                verdict: carried.verdict,
                offered,
                copy: current,
                written: true,
                calendar: calendarName(target.calendar_id),
                changed: plan.changed,
                after,
                zonesTo,
                t,
              });
              if (line) zoneLines.push(line);
            };
            if (carried.kind === 'single') {
              // The copy is a single event: it has one occurrence, and "this and
              // all following" is that one — so the whole copy IS the tail. It
              // leaves the group of heads and joins the new rows, or the split
              // would strand it with a group it no longer belongs to. Written
              // by its own id, on the zones it takes; a retry writes it again
              // by that id.
              updateSent = true;
              const savedSingle = await updateEvent(
                { ...carried.row, ...carried.zones, send_invitations: false },
                target.calendar_id,
              );
              sayZones();
              // Under the id the save left it: Exchange hands the copy back
              // under a new one, and the host moves its membership there.
              const copyId = seriesIdAfterSave(target, savedSingle);
              // Bookkeeping, not a refusal: this copy is on its way straight
              // back into the new group two steps down.
              await ungroupEvent(target.calendar_id, copyId, true).catch(
                () => undefined,
              );
              created.push({
                calendar_id: target.calendar_id,
                event_id: copyId,
                title: carried.row.title,
                starts_at: carried.row.start,
              });
            } else if (carried.kind === 'whole') {
              // Nothing of this copy comes before its cut point, so "this and
              // all following" is the whole copy (decision 118): cutting it
              // would leave a head that ends before it starts, hidden from the
              // views and still ringing. It is rewritten in place instead — its
              // id, and everything kept under it, stay — and like a single it
              // leaves the group of heads for the new one. Its row holds what
              // it repeats by from its cut on and its deleted occurrences,
              // carried along (decisions 152, 189), and its zones; how far its
              // occurrences move goes in the same write (95a).
              askable = true;
              updateSent = true;
              const savedWhole = await updateEvent(
                {
                  ...carried.row,
                  send_invitations: false,
                  ...(carried.shiftMinutes !== 0
                    ? { occurrence_shift_minutes: carried.shiftMinutes }
                    : {}),
                  ...(agreed ? { accepts_exception_loss: true } : {}),
                },
                target.calendar_id,
              );
              askable = false;
              sayZones();
              noteBack(savedWhole, target.calendar_id);
              // Under the id the save left it, as above.
              const wholeId = seriesIdAfterSave(target, savedWhole);
              await ungroupEvent(target.calendar_id, wholeId, true).catch(
                () => undefined,
              );
              created.push({
                calendar_id: target.calendar_id,
                event_id: wholeId,
                title: carried.row.title,
                starts_at: carried.row.start,
              });
            } else {
              splitAt = carried.cut;
              // Its new series from the cut: what it repeats by from there,
              // its deleted occurrences carried along (decisions 152, 189),
              // and its zones, decided before anything is written. Asked for
              // field by field: the row carries the copy's own id.
              const { row } = carried;
              const written = await wait(
                createsInSteps(
                  calendars.find((c) => c.id === target.calendar_id),
                  row.recurrence,
                ),
                () => writeSeriesSplit(
                  {
                    settle: () => settleEvent(current.id, target.calendar_id, current),
                    createTail: async () => {
                      tailSent = true;
                      const made = await createEvent(
                        {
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
                          // The copy keeps its own: what travels is what the
                          // appointment IS.
                          ...colourOf(current),
                          reminders: current.reminders,
                          sound: null,
                          attendees: current.attendees,
                          send_invitations: false,
                          ...organizerOf(current),
                          ...inviteWayOf(current),
                        },
                      );
                      tailMade = true;
                      return made;
                    },
                    // The cut can make the provider bring deleted occurrences
                    // back as well (a zone it writes again, 247); any it could not
                    // delete again are said with this pass's doubts (253).
                    truncate: async (headRule) => {
                      const cut = await updateEvent(
                        {
                          ...current,
                          recurrence: { exceptions: [], ...current.recurrence, rrule: headRule },
                          // The copies are the user's own bookkeeping — the invite
                          // went out from the anchor, and telling every copy's
                          // attendees again would mail them twice.
                          send_invitations: false,
                          truncate_tail_overrides: true,
                        },
                        target.calendar_id,
                        { before: current },
                      );
                      noteBack(cut, target.calendar_id);
                    },
                    removeTail: (tail) =>
                      deleteEventById(tail.id, tail.calendar_id, false),
                  },
                  carried.plan,
                ),
              );
              const tail = written.tail;
              sayZones();
              // Written, but the copy's old series may still run through the
              // cut (145): the new row is real, so it counts and is grouped, and
              // the doubt is said instead of offering to write it again.
              if (written.headCut === 'unsure') {
                unsure.push(
                  t('dialogs.eventGroupCarry.unsureCut', {
                    calendar: calendarName(target.calendar_id),
                    date: cutoffDay(carried.cut, i18n.language),
                  }),
                );
              }
              created.push({
                calendar_id: tail.calendar_id,
                event_id: tail.id,
                title: tail.title,
                starts_at: tail.start,
              });
            }
          } else if (offer && zoneMove) {
            // The series' zone, carried (stage 13): the copy is asked again as
            // it is now, and gets one write — or none, where it already stands
            // as the series does and nothing else changed.
            const verdict = zoneVerdictFor(
              zoneMove,
              current,
              calendars.find((c) => c.id === target.calendar_id),
              today,
            );
            const texts = textFields(plan.changed);
            const copyRow = current as CalendarEvent & CarryableFields;
            if (verdict.outcome === 'changed') {
              // Its rule, start, end, deletions and zone as the core wrote them
              // on the new clock; its changed occurrences move with it where
              // its calendar keeps them by slot (95a).
              const write: CalendarEvent = {
                ...carryOnto(copyRow, after, texts),
                start: verdict.start,
                end: verdict.end,
                recurrence: {
                  ...(current.recurrence ?? { exceptions: [] }),
                  rrule: verdict.rrule,
                  exceptions: verdict.exceptions,
                },
                // The zone of the start, and of the end as its own (E7).
                tzid: verdict.tzid,
                end_tzid: verdict.end_tzid,
                ...(verdict.shiftMinutes !== 0
                  ? { occurrence_shift_minutes: verdict.shiftMinutes }
                  : {}),
                send_invitations: false,
              };
              askable = true;
              const savedSeries = await updateEvent(
                agreed ? { ...write, accepts_exception_loss: true } : write,
                target.calendar_id,
              );
              askable = false;
              noteBack(savedSeries, target.calendar_id);
            } else if (verdict.outcome === 'unchanged') {
              // Already as the series stands: only its text, if that changed.
              // On a retry the copy was outstanding: its earlier write landed
              // after all, so it counts as written.
              if (texts.length === 0) {
                if (pending !== null) done += 1;
                continue;
              }
              noteBack(
                await updateEvent(carryOnto(copyRow, after, texts), target.calendar_id),
                target.calendar_id,
              );
            } else if (verdict.reason === 'not_a_series') {
              // No series there: its text only (146a). The series' start and
              // end are instants of the series; a single event elsewhere
              // would land on the series' first day, or end before it starts.
              if (texts.length === 0) continue;
              noteBack(
                await updateEvent(carryOnto(copyRow, after, texts), target.calendar_id),
                target.calendar_id,
              );
            } else {
              // A series that cannot take the zone keeps its times and zone,
              // and still gets its text (146a); either way it is named.
              const reason = zoneRefusalText(verdict as ZoneSeriesRefused, zonesTo, t);
              const calendar = calendarName(target.calendar_id);
              if (texts.length === 0) {
                zoneLines.push(
                  t('dialogs.eventGroupCarry.notChangedReason', { calendar, reason }),
                );
                continue;
              }
              noteBack(
                await updateEvent(carryOnto(copyRow, after, texts), target.calendar_id),
                target.calendar_id,
              );
              zoneLines.push(
                t('dialogs.eventGroupCarry.changedWithoutZone', { calendar, reason }),
              );
            }
          } else {
            const cal = calendars.find((c) => c.id === target.calendar_id);
            // The event's own zones, or times of day it got (3.9a): the copy
            // is asked again as it is now, and gets the other changes with
            // the zones it takes, or without them, named (146a, K4, K12).
            const asked =
              copyZones && device
                ? copyZonesVerdict(copyZones.question, current, after, plan.changed, cal, device)
                : null;
            const carried = asked
              ? copyZonesCarry(asked, plan.changed, after)
              : { fields: plan.changed, zones: null };
            if (asked && carried.fields.length === 0 && carried.zones === null) {
              // Nothing to write. Already on the zones: on a retry the copy
              // was outstanding, so its earlier write landed after all and
              // it counts as written. Refused: named, never retried.
              if (asked.outcome === 'unchanged') {
                if (pending !== null) done += 1;
              } else {
                const line = copyZonesReport({
                  verdict: asked,
                  offered: copyZones?.verdicts[carryTargetKey(target)] ?? null,
                  copy: current,
                  written: false,
                  calendar: calendarName(target.calendar_id),
                  changed: plan.changed,
                  after,
                  zonesTo,
                  t,
                });
                if (line) zoneLines.push(line);
              }
              continue;
            }
            const next = carryOnto(
              current as CalendarEvent & CarryableFields,
              after,
              carried.fields,
            );
            // A copy that is a series moves as the anchor did when its start
            // moved or it switched between all-day and a time of day: its rule,
            // its deleted occurrences and its zone go along, as from its own
            // start (decision 198). Moved only in its start, it repeated on its
            // old days next to the anchor's new ones. A rule that cannot move
            // reports the copy, with the reason (193).
            const wholePlan =
              current.recurrence?.rrule &&
              (Date.parse(next.start) !== Date.parse(current.start) ||
                next.all_day !== current.all_day)
                ? planSeriesSplit(
                    current,
                    current.start,
                    (await readSeriesRows(current, getSeriesRows)).rows,
                  )
                : null;
            const seriesWrite =
              wholePlan?.kind === 'whole'
                ? {
                    ...next,
                    ...tailSeriesFor({
                      master: current,
                      endsByDate: endsByDateOf(cal),
                      cutoffIso: current.start,
                      plan: wholePlan,
                      tail: { start: next.start, all_day: next.all_day },
                      opened: current.start,
                      whole: true,
                      // One that gets times of day starts on its calendar's
                      // default zone (E1), or on the zone it takes (T10):
                      // its rule and deletions are read on that clock.
                      calendar: calendarZoneFacts(cal),
                      ...(carried.zones ? { zone: carried.zones.tzid } : {}),
                    }),
                  }
                : next;
            const write = carried.zones
              ? { ...seriesWrite, tzid: carried.zones.tzid, end_tzid: carried.zones.end_tzid }
              : seriesWrite;
            askable = true;
            const savedSeries = await updateEvent(
              agreed ? { ...write, accepts_exception_loss: true } : write,
              target.calendar_id,
            );
            askable = false;
            noteBack(savedSeries, target.calendar_id);
            const line =
              asked &&
              copyZonesReport({
                verdict: asked,
                offered: copyZones?.verdicts[carryTargetKey(target)] ?? null,
                copy: current,
                written: true,
                calendar: calendarName(target.calendar_id),
                changed: plan.changed,
                after,
                zonesTo,
                t,
              });
            if (line) zoneLines.push(line);
          }
          done += 1;
        } catch (err) {
          // An occurrence or single whose answer was lost may have landed:
          // offered again, and counted as written if it moved (3.9b).
          if (updateSent && !writeNeverLanded(err)) lostWrites.current.add(targetKey(target));
          // A split whose new series could not be taken back may show this copy
          // twice from the cut. Reporting that as "not changed" would be the
          // opposite of true, and trying again would write the new series a
          // second time: it is said in its own words, and not offered again.
          // So is a new part the provider created and could neither complete
          // nor delete again (decisions 203, 210): the old series runs on uncut.
          if (seriesTailMayStand(err) && splitAt != null) {
            unsure.push(
              t('dialogs.eventGroupCarry.newPartMayStand', {
                calendar: calendarName(target.calendar_id),
                date: cutoffDay(splitAt, i18n.language),
              }),
            );
            continue;
          }
          if (seriesMaybeShownTwice(err) && splitAt != null) {
            unsure.push(
              t('dialogs.eventGroupCarry.maybeShownTwice', {
                calendar: calendarName(target.calendar_id),
                date: cutoffDay(splitAt, i18n.language),
              }),
            );
            continue;
          }
          if (landed) {
            // Its standalone stands and joins the new rows: written, with the
            // failure after it said, and not offered again.
            done += 1;
            unsure.push(
              `${calendarName(target.calendar_id)}: ${eventWriteErrorMessage(err, t)}`,
            );
            continue;
          }
          if (standaloneSent && carvedAt && !writeNeverLanded(err)) {
            // Its standalone may stand, its answer lost, say: said, and not
            // offered again, which would make a second one.
            unsure.push(
              t('dialogs.eventGroupCarry.standaloneMayStand', {
                calendar: calendarName(target.calendar_id),
                date: cutoffDay(carvedAt, i18n.language),
                reason: eventWriteFailureReason(err, t),
              }),
            );
            continue;
          }
          if (tailSent && !tailMade && splitAt != null && !writeNeverLanded(err)) {
            // Its new series may stand, its answer lost, say: said, and not
            // offered again, which would write it a second time.
            unsure.push(
              t('dialogs.eventGroupCarry.tailMayStand', {
                calendar: calendarName(target.calendar_id),
                date: cutoffDay(splitAt, i18n.language),
                reason: eventWriteFailureReason(err, t),
              }),
            );
            continue;
          }
          failed.push(target);
          // A copy whose series would lose occurrences is asked about once,
          // after every other copy is written (decision 251): the question says
          // what and how many.
          const loss = exceptionsLossOf(err);
          if (loss && askable && !agreed) {
            asked.push({ target, loss });
            continue;
          }
          // Nothing was written for this copy: a rule that cannot move with the
          // new date says so (decision 193), anything else in words, a
          // provider's refusal included (decisions 243-253).
          lastError =
            err instanceof TailShiftRefusedError
              ? t('dialogs.eventGroupCarry.shiftRefused', {
                  calendar: calendarName(target.calendar_id),
                  reason: t(`dialogs.moveScope.refusal.${err.reason}`),
                })
              : eventWriteErrorMessage(err, t);
          setError(lastError);
        }
      }
    } finally {
      // Closed before the report: what it says comes after the dialog is gone.
      await releaseWait();
    }
    // The rows this carry created are copies of each other exactly as the ones
    // it came from were — so they are told so. Without this, an occurrence or
    // "and all following" edit would quietly UNDO the grouping from that point
    // on: the appointment the user had just made one row would be four again.
    //
    // A failure here leaves the writes done and correct, so it is not counted
    // against any copy; it is said in its own words, because the group is what
    // the user came for.
    // Tie the new rows together even if the user has already closed this: they
    // are written either way, and the grouping is a local step that needs no
    // dialog. The successor is left out when the anchor's own new row is an
    // override — its id carries `::rid::`, which no group lookup resolves, so
    // registering it would add a member nothing can ever match; the created
    // rows are still tied to each other.
    const members = [...(successor ? [successor] : []), ...created];
    let regroupFailed = false;
    if (members.length >= 2) {
      try {
        // A "this and all following" that rewrote the anchor's whole series in
        // place (decision 118) left it where it was: in THIS group, among the
        // heads of the copies. Grouping the new rows with it would pull them
        // in there too — heads and tails one appointment again. So it leaves
        // first, as bookkeeping. Asked, not assumed: on a retry it may already
        // be in the new group, and taking it out of that one would undo it.
        if (successor) {
          const [current] = await eventGroupsForEvents([successor]);
          if (current?.id === group.id) {
            await ungroupEvent(successor.calendar_id, successor.event_id, true);
          }
        }
        await groupEvents(members);
      } catch {
        regroupFailed = true;
      }
    }
    if (!open.current) {
      // Gone before the pass ended: a copy that may now show twice is still
      // said (210), as nothing else will. And the views read again: closing
      // the dialog made them read before the last copy and the grouping were
      // written.
      // So is a copy that did not get the zone (146a).
      const spoken = [...zoneLines, ...unsure];
      if (spoken.length > 0) announce(spoken.join(' '));
      onChanged?.();
      return;
    }
    setCreatedRows(created);
    const allDoubts = [...doubts, ...unsure];
    setDoubts(allDoubts);
    const allZoneNotes = [...zoneNotes, ...zoneLines];
    setZoneNotes(allZoneNotes);
    // Said once, with whatever else this pass reports: the live region keeps
    // only the last of two announcements in the same frame.
    const doubtful = unsure.length === 0 ? '' : ` ${unsure.join(' ')}`;
    const zoneSaid = zoneLines.length === 0 ? '' : ` ${zoneLines.join(' ')}`;
    // Why the copies somebody else organizes were not changed (77a).
    const why = lockedOut
      .map((target) =>
        t('dialogs.eventGroupCarry.skippedInvitation', {
          calendar: calendarName(target.calendar_id),
        }),
      )
      .join(' ');
    // What this pass says after its first sentence: the earlier pass's rest
    // first, as its copies come first among the ones not changed.
    const reportTail = `${earlier}${why === '' ? '' : ` ${why}`}${zoneSaid}${doubtful}`;
    setBusy(false);
    onChanged?.();
    // The whole point of the dialog: say what actually happened, including
    // what did not.
    // The copies a pass before this one left outstanding stay so.
    const outstanding = [...kept, ...failed];
    if (outstanding.length > 0) {
      // Named by CALENDAR, not by title: every copy of an appointment carries
      // the same title — that is what made them a group — so a list of titles
      // told the user nothing about which copy is now out of step.
      const names = outstanding.map((target) => calendarName(target.calendar_id));
      setOutcome({ kind: 'partly', done, failed: outstanding });
      setPending(outstanding);
      const partly = t('dialogs.eventGroupCarry.partly', { done, failed: names.join(', ') });
      // The question comes now, once, for every copy that would lose
      // occurrences, and the report waits for its answer: Cancel says it,
      // with the last failure the question cut off; a yes says its rest with
      // the next pass's report.
      if (asked.length > 0) {
        const rest = `${earlier}${lastError === '' ? '' : ` ${lastError}`}${
          why === '' ? '' : ` ${why}`
        }${zoneSaid}${doubtful}`;
        lossYes.current = false;
        setLossAsk({ asked, said: `${partly}${rest}`, rest });
        return;
      }
      // One announcement, not two: the live region keeps only the last of
      // two in the same frame.
      announce(`${partly}${reportTail}`);
      // Stays open. A half-carried group is exactly the state this feature
      // exists to prevent, so the user has to see it and can retry the rest.
      // (The focus happens in the effect below — at this point React has not
      // rendered the note yet, so there is nothing here to focus.)
      return;
    }
    if (regroupFailed) {
      // Every copy was written; only the new rows are not tied together yet.
      // Said, and left on screen, because "the appointment is one row again" is
      // what the user was promised.
      setOutcome({ kind: 'regroup', done });
      setPending([]);
      announce(`${t('dialogs.eventGroupCarry.regroupFailed', { count: done })}${reportTail}`);
      return;
    }
    if (allDoubts.length > 0 || allZoneNotes.length > 0) {
      // No copy is left to offer again, but some may show twice, or did not
      // get the zone: closing would take the only words that say which ones.
      setOutcome({ kind: 'written', done });
      setPending([]);
      announce(`${t('dialogs.eventGroupCarry.done', { count: done })}${reportTail}`);
      return;
    }
    announce(`${t('dialogs.eventGroupCarry.done', { count: done })}${reportTail}`);
    onClose();
  };

  return (
    <>
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('dialogs.eventGroupCarry.title')}
      describedById={messageId}
    >
      {outcome ? (
        <FocusableNote
          ref={outcomeRef}
          id={messageId}
          className="form__hint form__hint--warning"
        >
          {outcome.kind === 'regroup'
            ? t('dialogs.eventGroupCarry.regroupFailed', { count: outcome.done })
            : outcome.kind === 'written'
              ? t('dialogs.eventGroupCarry.done', { count: outcome.done })
              : t('dialogs.eventGroupCarry.partly', {
                  done: outcome.done,
                  failed: outcome.failed
                    .map((target) => calendarName(target.calendar_id))
                    .join(', '),
                })}
        </FocusableNote>
      ) : nothingToCarry ? (
        // No copy can take the change: the dialog can only close, and says
        // why in one message, each copy's reason included.
        <FocusableNote id={messageId} className="form__message">
          {[
            t('dialogs.eventGroupCarry.nothingToCarry'),
            ...zoneReasons,
            ...plan.skipped.map((target) =>
              t('dialogs.eventGroupCarry.skipped', {
                calendar: calendarName(target.calendar_id),
              }),
            ),
          ].join(' ')}
        </FocusableNote>
      ) : (
        <FocusableNote id={messageId} className="form__message">
          {offerMessage}
        </FocusableNote>
      )}

      {/* Which occurrences this is about. Without it the question reads the
          same whether it will touch one appointment or a hundred. */}
      {!outcome && scope !== 'series' && (
        <FocusableNote className="form__hint">
          {t(
            scope === 'future'
              ? 'dialogs.eventGroupCarry.scopeFuture'
              : 'dialogs.eventGroupCarry.scopeOccurrence',
          )}
        </FocusableNote>
      )}

      {/* Named by their calendar. The title is the same on every copy — that
          is what made them a group — and the stored one is the title the copy
          had when it JOINED, which an edit since then has already outdated. */}
      {!nothingToCarry &&
        targets.map((target) => (
          <FocusableNote
            key={`${target.calendar_id} ${target.event_id}`}
            className="form__message"
          >
            {t('dialogs.eventGroupCarry.target', {
              calendar: calendarName(target.calendar_id),
            })}
          </FocusableNote>
        ))}

      {/* The copies that will not get the zone, have no occurrence there
          (K11) or from the cut on, or have a rule that cannot move with the
          tail (3.9d), each with its reason (146a), before the user decides —
          as the read-only ones below. */}
      {!outcome &&
        !nothingToCarry &&
        zoneReasons.map((reason) => (
          <FocusableNote key={reason} className="form__hint form__hint--warning">
            {reason}
          </FocusableNote>
        ))}

      {/* The copies it may not write. Said BEFORE the user decides, because
          "carry to all" that silently means "to some" is the contradiction
          this feature exists to prevent. */}
      {!nothingToCarry &&
        plan.skipped.map((target) => (
          <FocusableNote
            key={`skip ${target.calendar_id} ${target.event_id}`}
            className="form__hint form__hint--warning"
          >
            {t('dialogs.eventGroupCarry.skipped', {
              calendar: calendarName(target.calendar_id),
            })}
          </FocusableNote>
        ))}

      {/* The copies written whose series may show twice. Each is its own
          note, so the list is read one copy at a time. */}
      {doubts.map((doubt) => (
        <FocusableNote key={doubt} className="form__hint form__hint--warning">
          {doubt}
        </FocusableNote>
      ))}

      {/* The copies that did not get the zone, had no occurrence there
          (K11) or from the cut on, or whose rule cannot move (193), as the
          passes said them: never offered again, so named here. */}
      {zoneNotes.map((note) => (
        <FocusableNote key={note} className="form__hint form__hint--warning">
          {note}
        </FocusableNote>
      ))}

      {error && (
        <p className="form__error" role="alert">
          {error}
        </p>
      )}

      <div className="form__actions">
        <button
          ref={closeRef}
          type="button"
          onClick={onClose}
          className="form__action"
        >
          {t(
            outcome || nothingToCarry
              ? 'dialogs.eventGroupCarry.dismiss'
              : 'dialogs.eventGroupCarry.keep',
          )}
        </button>
        {/* Nothing is left to try once no copy is outstanding, and nothing to
            carry where no copy can take the change. */}
        {outcome?.kind !== 'written' && !nothingToCarry && (
          <button
            type="button"
            onClick={() => void carry()}
            className="form__action form__action--primary"
            aria-disabled={busy || !canRetry || undefined}
          >
            {t(
              outcome
                ? 'dialogs.eventGroupCarry.retry'
                : 'dialogs.eventGroupCarry.carry',
            )}
          </button>
        )}
      </div>
    </Modal>
    {waitDialog}
    {lossAsk && (
      <ConfirmDialog
        isOpen
        onClose={() => {
          // Cancel: the pass's report, which waited for the answer. The
          // confirm dialog closes after its yes too, and then says nothing.
          if (!lossYes.current) announce(lossAsk.said);
          setLossAsk(null);
        }}
        title={t('dialogs.event.exceptionsLoss.title')}
        message={t('dialogs.eventGroupCarry.lossMessage', {
          count: lossAsk.asked.length,
          copies: lossAsk.asked
            .map(({ target, loss }) => {
              const { what, lost } = exceptionsLossSentences(loss, t);
              return `${calendarName(target.calendar_id)}: ${what} ${lost}`;
            })
            .join(' '),
        })}
        confirmLabel={t('dialogs.eventGroupCarry.lossConfirm')}
        onConfirm={() => {
          // Only these copies, now with the consent for each.
          lossYes.current = true;
          const only = lossAsk.asked.map(({ target }) => target);
          setLossAsk(null);
          void carry(only, new Set(only.map(targetKey)), lossAsk.rest);
        }}
      />
    )}
    </>
  );
}

/** One copy, as a key: its calendar and its id. */
function targetKey(target: CarryTarget): string {
  return `${target.calendar_id}\u0000${target.event_id}`;
}

function sameTarget(a: CarryTarget, b: CarryTarget): boolean {
  return a.calendar_id === b.calendar_id && a.event_id === b.event_id;
}
