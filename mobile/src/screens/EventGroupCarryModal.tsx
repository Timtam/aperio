import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { writeErrorMessage,
  eventWriteFailureReason,
  writeNeverLanded,
  deletionsNotRestoredSentence,
  exceptionsLossOf,
  exceptionsLossSentences,
  type ExceptionsLoss,
  carvedOccurrenceKeptSentence,
  removeOriginalAfterCopy,
} from '@aperio/shared';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Pressable,
  StyleSheet,
  Text,
  type TextInstance,
} from 'react-native';

import {
  carryOnto,
  futureCarryFor,
  occurrenceCarryFor,
  occurrenceWrites,
  organizerOf,
  inviteWayOf,
  planCarry,
  planSeriesSplit,
  tailSeriesFor,
  seriesIdAfterSave,
  seriesIdOf,
  endsByDateOf,
  TailShiftRefusedError,
  cutoffDay,
  readSeriesRows,
  seriesMaybeShownTwice,
  seriesTailMayStand,
  createsInSteps,
  colourOf,
  writeSeriesSplit,
  textFields,
  calendarZoneFacts,
  carryTargetKey,
  copyZonesCarry,
  copyZonesReport,
  copyZonesVerdict,
  deviceZoneFacts,
  deviceZoneName,
  zoneRefusalText,
  zoneVerdictFor,
  carryZonesNamed,
  type CarryableFields,
  type ZoneSeriesRefused,
} from '@aperio/shared';

import {
  addEventExdate,
  createEvent,
  deleteEvent,
  getEventById,
  getSeriesRows,
  listCalendars,
  settleEvent,
  updateEvent,
  type Calendar,
  type CalendarEvent,
} from '../api/calendar';
import {
  eventGroupsForEvents,
  groupEvents,
  ungroupEvent,
  type NewGroupMember,
} from '../api/eventGroups';
import { FormScrollView } from '../components/FormScrollView';
import { useCancelHeader } from '../components/useCancelHeader';
import type { RootStackScreenProps } from '../navigation/types';
import { askNative } from '../components/askNative';
import { carryOfferOf } from '../state/carryOffer';
import { holdStepWriteWait, stepWriteWait } from '../state/stepWriteWait';
import { useThemedStyles, type ThemeColors } from '../theme';

// Carrying a change to the other copies (DESIGN-event-groups.md, Stufe 2) —
// the RN twin of the desktop EventGroupCarryDialog.
//
// The question is asked AFTER the edit is saved, never before: the user's
// change is safe whatever they answer, so it can only ever add work, and
// cancelling costs nothing. On the phone the editor asks it, as a native
// alert that says what the carry will do (`carryQuestion` in
// state/carryOffer.ts; Toni, 2026-11-30). This screen opens on yes, starts
// the carry at once and reports what it did — including the copies it could
// not touch, because a colleague's calendar is read-only and skipping it
// quietly is how a group ends up meaning two different times.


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

export default function EventGroupCarryModal({
  route,
  navigation,
}: RootStackScreenProps<'EventGroupCarry'>) {
  const {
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
    followUp = null,
  } = route.params;
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  // Leaving opens the invitation offer that waited on the carry (E11), as
  // the desktop's dialog host does: the send screen takes this one's place.
  const leaving = useRef(false);
  const leave = useCallback(() => {
    leaving.current = true;
    if (followUp) navigation.replace('SendInvitation', followUp);
    else navigation.goBack();
  }, [followUp, navigation]);
  // Every other way out goes there too: the swipe, Android's back button,
  // VoiceOver's escape (review round 3, finding 11). The replace itself
  // passes, marked by `leaving`.
  useEffect(() => {
    if (!followUp) return;
    return navigation.addListener('beforeRemove', (event) => {
      if (leaving.current) return;
      event.preventDefault();
      leave();
    });
  }, [followUp, navigation, leave]);
  const header = useMemo(
    () => ({
      setOptions: (options: Parameters<typeof navigation.setOptions>[0]) =>
        navigation.setOptions(options),
      goBack: leave,
    }),
    [navigation, leave],
  );
  useCancelHeader(header);

  // `null` until they arrive: an empty list makes every copy look read-only,
  // and the screen would state that as fact while it simply did not know yet.
  const [calendars, setCalendars] = useState<Calendar[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /**
   * What the last attempt achieved, once some of it failed.
   *
   * A partial carry is the one outcome the user must act on — the group now
   * means two different things — and it used to be spoken once into a screen
   * that was already dismissing itself. It stays instead, and the button
   * retries exactly what is left.
   */
  const [outcome, setOutcome] = useState<CarryOutcome | null>(null);
  const [pending, setPending] = useState<CarryTarget[] | null>(null);
  /** The rows written so far, kept across a retry so the regrouping at the end
   *  ties ALL of them together and not just the last pass's. */
  const [createdRows, setCreatedRows] = useState<NewGroupMember[]>([]);
  /** What a pass said about copies whose series may now show twice, kept
   *  across a retry: they are written and not offered again, so this is the
   *  only place they are still named. Mirrors the desktop. */
  const [doubts, setDoubts] = useState<string[]>([]);
  /** What a pass said about copies that did not get the zone (146a), kept
   *  across a retry: such a copy is not offered again, so this is where it is
   *  still named. Mirrors the desktop. */
  const [zoneNotes, setZoneNotes] = useState<string[]>([]);
  /** Whether the question about copies whose series would lose occurrences
   *  (decision 251) is open: it has the cursor until it is answered. */
  const [asking, setAsking] = useState(false);
  /** The outcome line, which takes the cursor whenever a pass ends with an
   *  outcome, as the desktop's outcome note does, and what it then reads: the
   *  outcome, the last failure and this pass's doubts, in one utterance. */
  const outcomeRef = useRef<TextInstance>(null);
  const [outcomeSaid, setOutcomeSaid] = useState('');
  const carryRef = useRef<
    (only?: CarryTarget[], consent?: ReadonlySet<string>, earlier?: string) => Promise<void>
  >(async () => undefined);
  /**
   * Whether this screen is still here.
   *
   * The carry is a loop of provider round trips, and the header's Cancel (or
   * a back swipe) does not interrupt it: the loop went on writing copy after
   * copy into a screen the user had left, then called `goBack()` from an
   * unmounted screen and popped whatever they had opened since. The writes
   * already issued cannot be recalled, but the remaining ones stop.
   */
  const alive = useRef(true);
  /** The copies whose occurrence or single went out on an earlier pass and
   *  whose answer was lost (3.9b), by `targetKey`: one of them with no
   *  occurrence there on a retry moved with that write, and counts as
   *  written. Mirrors the desktop. */
  const lostWrites = useRef(new Set<string>());
  useEffect(
    () => () => {
      alive.current = false;
    },
    [],
  );

  useEffect(() => {
    let cancelled = false;
    void listCalendars()
      .then((cals) => {
        if (!cancelled) setCalendars(cals);
      })
      .catch(() => {
        // Still `null`, so the screen keeps saying "loading" rather than
        // announcing every copy as read-only — which is a claim, not a
        // fallback.
        if (!cancelled) setCalendars([]);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const calendarName = useCallback(
    (id: string) => calendars?.find((c) => c.id === id)?.name ?? id,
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
          const cal = calendars?.find((c) => c.id === id);
          // Unknown means a calendar this device no longer holds — treated as
          // unwritable rather than tried and failed halfway through.
          return cal != null && !cal.read_only;
        },
        (calendarId, eventId) =>
          group.members.find(
            (m) => m.calendar_id === calendarId && m.event_id === eventId,
          )?.title ?? eventId,
      ),
    [group, anchor, before, after, calendars],
  );

  // A series' zone carried to its copies (stage 13), or the event's own
  // zones (3.9a), its occurrence's (3.9c) or its tail's (3.9d): the offer
  // from each copy's verdict as read before the question. Mirrors the
  // desktop.
  const { zonesTo } = useMemo(
    () => carryZonesNamed({ zoneMove, copyZones, occurrences, future, after }),
    [zoneMove, copyZones, occurrences, future, after],
  );
  const offer = useMemo(
    () =>
      calendars != null
        ? carryOfferOf(
            plan,
            scope,
            zoneMove != null,
            zoneVerdicts,
            copyZones,
            after,
            occurrences,
            future,
          )
        : null,
    [calendars, scope, zoneMove, zoneVerdicts, copyZones, after, plan, occurrences, future],
  );

  // After a partial carry, only what is still outstanding.
  const targets = pending ?? offer?.targets ?? plan.targets;
  // A regroup that failed is retried on its own — there are no copies left to
  // write, and the button must not announce itself disabled when it is the only
  // way to put the appointment back together.
  const canRetry = targets.length > 0 || outcome?.kind === 'regroup';

  /**
   * `only`: the copies to write this pass, the ones the question was about;
   * `consent`: the copies whose series' write carries the user's yes;
   * `earlier`: what the pass that asked did not get to say, said with this
   * pass's outcome. Every other outstanding copy stays outstanding. Mirrors
   * the desktop.
   */
  const carry = useCallback(async (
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
    // The last failure said on screen, which the outcome line reads too.
    let lastError = '';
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
    // The rows created so far, to be joined into a group of their own — the
    // earlier passes' included, so a retry ties the whole set together.
    const created: NewGroupMember[] = [...createdRows];
    let done = outcome?.done ?? 0;
    // The "please wait" dialog while a copy's new series is created in steps
    // (decisions 227, 265): opened at the first copy that needs it, and held
    // until the pass is done. Mirrors the desktop.
    const releaseWait = holdStepWriteWait();
    try {
      for (const target of list) {
        // The user left. Stop writing copies into a screen that is gone; what
        // the ones written left is still tied together and said below.
        if (!alive.current) break;
        // The question's yes, for this copy's series (decision 251).
        const agreed = consent?.has(targetKey(target)) ?? false;
        // Only a write of the copy's whole series asks; a split's cut says the
        // sentence, as in the editor (a yes would write its new series again).
        let askable = false;
        // Where this copy's series is split, once it is: a failure after that
        // names the day. Mirrors the desktop.
        let splitAt: string | null = null;
        // Whether part of this copy's carry stands already (its standalone):
        // a failure after that is never "not changed".
        let landed = false;
        // Whether its standalone went out: one whose answer was lost may
        // stand; and the slot it stands at, the copy's own (3.9b). Mirrors
        // the desktop.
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
          if (scope === 'occurrence' && occurrence) {
            // What the edit did to the anchor's occurrence, done to the one
            // that stands for it in this copy (3.9b, K9 to K11): inside its
            // series where its calendar keeps a changed occurrence, else
            // carved out at ITS slot; a single copy near it as the single it
            // is; nothing where its series has none there. Mirrors the
            // desktop.
            const rows = (await readSeriesRows(current, getSeriesRows)).rows;
            const carried = occurrenceCarryFor({
              copy: current as CalendarEvent & CarryableFields,
              slot: occurrence,
              slotAllDay: occurrences?.slotAllDay ?? before.all_day,
              rows: rows as (CalendarEvent & CarryableFields)[],
              // Every target's calendar is in the list: a failed list
              // leaves none, and every copy skipped (`planCarry`).
              calendar: calendars?.find((c) => c.id === target.calendar_id),
              before,
              after,
              changed: plan.changed,
              device: device ?? undefined,
            });
            if (carried.kind === 'none') {
              if (carried.reason === 'no_occurrence' && lostWrites.current.has(targetKey(target))) {
                // Its earlier write went out and its answer was lost: it
                // landed after all, and the copy counts as written.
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
                // Its occurrence names no instant: named like a failure,
                // on screen as to the screen reader, and offered again.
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
              // already or cannot take them (E11): nothing is written. On a
              // retry, already on them counts as written; refused is named,
              // never retried. Mirrors the desktop.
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
              // The standalone first, then the skip (decision 277).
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
              // Written where it stands: its occurrence inside its series,
              // or the single it is (K10), by its own id.
              updateSent = true;
              const saved = await updateEvent(
                { ...carried.row, ...carried.zones, send_invitations: false },
                target.calendar_id,
              );
              sayZones();
              // An Exchange occurrence handed back as a single of its own
              // joins the new rows (79b); an id that still names its series,
              // or a single copy, never does.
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
            // `futureCarryFor`). Mirrors the desktop.
            const rows = (await readSeriesRows(current, getSeriesRows)).rows;
            const carried = futureCarryFor({
              copy: current as CalendarEvent & CarryableFields,
              cutoffIso: occurrence,
              rows,
              calendar: calendars?.find((c) => c.id === target.calendar_id),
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
              const written = await stepWriteWait(
                createsInSteps(
                  calendars?.find((c) => c.id === target.calendar_id),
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
                      deleteEvent(tail.id, tail.calendar_id, false),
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
            // as the series does and nothing else changed. Mirrors the desktop.
            const verdict = zoneVerdictFor(
              zoneMove,
              current,
              calendars?.find((c) => c.id === target.calendar_id),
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
            const cal = calendars?.find((c) => c.id === target.calendar_id);
            // The event's own zones, or times of day it got (3.9a): the copy
            // is asked again as it is now, and gets the other changes with
            // the zones it takes, or without them, named (146a, K4, K12).
            // Mirrors the desktop.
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
          // Mirrors the desktop. So is a new part the provider created and
          // could neither complete nor delete again (decisions 203, 210).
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
              `${calendarName(target.calendar_id)}: ${writeErrorMessage(err, t)}`,
            );
            continue;
          }
          if (standaloneSent && carvedAt && !writeNeverLanded(err)) {
            // Its standalone may stand, its answer lost, say: said, and not
            // offered again, which would make a second one. Mirrors the
            // desktop.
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
          // A copy whose rule cannot move with the new date wrote nothing, and
          // the user learns why (decision 193).
          const message =
            err instanceof TailShiftRefusedError
              ? t('dialogs.eventGroupCarry.shiftRefused', {
                  calendar: calendarName(target.calendar_id),
                  reason: t(`dialogs.moveScope.refusal.${err.reason}`),
                })
              : writeErrorMessage(err, t);
          if (!alive.current) break;
          setError(message);
          // Said with the outcome, by the outcome line: announced here as well,
          // or through a live region, it cut the outcome off (Android) or was
          // cut off by it (iOS).
          lastError = message;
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
    // Done even if the user has already left: the rows are written either way,
    // and tying them together is a local step that needs no screen. Leaving it
    // undone would be the one lasting consequence of walking away.
    // The successor is left out when the anchor's own new row is an override —
    // its id carries `::rid::`, which no group lookup resolves, so registering
    // it would add a member nothing can ever match; the created rows are still
    // tied to each other.
    const members = [...(successor ? [successor] : []), ...created];
    let regroupFailed = false;
    if (members.length >= 2) {
      try {
        // A "this and all following" that rewrote the anchor's whole series in
        // place (decision 118) left it where it was: in THIS group, among the
        // heads of the copies. Grouping the new rows with it would pull them
        // in there too. So it leaves first, as bookkeeping — asked, not
        // assumed, because on a retry it may already be in the new group.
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
    if (!alive.current) {
      // Gone before the pass ended: a copy that may now show twice is still
      // said (210), as nothing else will. Mirrors the desktop.
      // So is a copy that did not get the zone (146a).
      const spoken = [...zoneLines, ...unsure];
      if (spoken.length > 0) AccessibilityInfo.announceForAccessibility(spoken.join(' '));
      return;
    }
    setCreatedRows(created);
    const allDoubts = [...doubts, ...unsure];
    setDoubts(allDoubts);
    const allZoneNotes = [...zoneNotes, ...zoneLines];
    setZoneNotes(allZoneNotes);
    // Said once, with whatever else this pass reports, by the outcome line that
    // takes the cursor: a second utterance in the same frame would cut the
    // first off, and a queued announcement is queued on iOS only. The copies
    // that did not get the zone come first, as they do on the desktop.
    const doubtful = `${zoneLines.length === 0 ? '' : ` ${zoneLines.join(' ')}`}${
      unsure.length === 0 ? '' : ` ${unsure.join(' ')}`
    }`;
    const failure = lastError === '' ? '' : ` ${lastError}`;
    setBusy(false);
    // The whole point of the screen: say what actually happened, including
    // what did not.
    // The copies a pass before this one left outstanding stay so.
    const outstanding = [...kept, ...failed];
    if (outstanding.length > 0) {
      // Named by CALENDAR, not by title: every copy of an appointment carries
      // the same title — that is what made them a group — so a list of titles
      // said nothing about which copy is now out of step.
      const names = outstanding.map((target) => calendarName(target.calendar_id));
      // The earlier pass's rest first, as its copies come first among the
      // ones not changed.
      setOutcomeSaid(
        `${t('dialogs.eventGroupCarry.partly', { done, failed: names.join(', ') })}${earlier}${failure}${doubtful}`,
      );
      setOutcome({ kind: 'partly', done, failed: outstanding });
      setPending(outstanding);
      // The question comes now, once, for every copy that would lose
      // occurrences, and the outcome line waits for its answer: after Cancel
      // it takes the cursor and says the pass's report; a yes says its rest
      // — why the copies it does not write again were not changed, and this
      // pass's doubts — with the next pass's outcome.
      if (asked.length > 0) {
        const rest = `${earlier}${failure}${doubtful}`;
        setAsking(true);
        // A native alert (Toni, 2026-11-30), above this sheet.
        void askNative(
          {
            title: t('dialogs.event.exceptionsLoss.title'),
            message: t('dialogs.eventGroupCarry.lossMessage', {
              count: asked.length,
              copies: asked
                .map(({ target, loss }) => {
                  const { what, lost } = exceptionsLossSentences(loss, t);
                  return `${calendarName(target.calendar_id)}: ${what} ${lost}`;
                })
                .join(' '),
            }),
            confirm: t('dialogs.eventGroupCarry.lossConfirm'),
          },
          t('dialogs.cancel'),
          true,
        ).then((yes) => {
          setAsking(false);
          if (!yes) return;
          // Only these copies, now with the consent for each — through the
          // carry of the latest render, which knows what is pending.
          const these = asked.map(({ target }) => target);
          void carryRef.current(these, new Set(these.map(targetKey)), rest);
        });
        return;
      }
      // Stays open: a half-carried group is the state this feature exists to
      // prevent, so it has to be seen, and the rest can be retried.
      return;
    }
    if (regroupFailed) {
      // Every copy was written; only the new rows are not tied together yet.
      // Said, and left on screen, because "the appointment is one row again" is
      // what the user was promised.
      setOutcomeSaid(
        `${t('dialogs.eventGroupCarry.regroupFailed', { count: done })}${earlier}${doubtful}`,
      );
      setOutcome({ kind: 'regroup', done });
      setPending([]);
      return;
    }
    if (allDoubts.length > 0 || allZoneNotes.length > 0) {
      // No copy is left to offer again, but some may show twice, or did not
      // get the zone: leaving would take the only words that say which ones.
      setOutcomeSaid(`${t('dialogs.eventGroupCarry.done', { count: done })}${earlier}${doubtful}`);
      setOutcome({ kind: 'written', done });
      setPending([]);
      return;
    }
    AccessibilityInfo.announceForAccessibility(
      `${t('dialogs.eventGroupCarry.done', { count: done })}${earlier}`,
    );
    leave();
  }, [
    busy,
    calendars,
    targets,
    pending,
    outcome,
    createdRows,
    doubts,
    zoneNotes,
    offer,
    zoneMove,
    copyZones,
    occurrences,
    future,
    zonesTo,
    successor,
    group.id,
    plan.changed,
    before,
    after,
    scope,
    occurrence,
    calendarName,
    t,
    i18n.language,
    leave,
  ]);
  // The question's yes carries again through the carry of the latest render.
  carryRef.current = carry;

  // Every outcome puts the cursor on the outcome line, which reads what the
  // pass has to say, as the desktop focuses its outcome note. The outcome
  // 'written' also removes the button that held the cursor: without a new
  // place it was stranded, and the screen reader jumped to the top. While
  // the question about lost occurrences is open, it has the cursor; the line
  // takes it once the question is answered with Cancel. A yes starts a pass,
  // whose own outcome takes it when that pass ends.
  useEffect(() => {
    if (!outcome || asking || busy) return;
    requestAnimationFrame(() => {
      const tag = findNodeHandle(outcomeRef.current);
      if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    });
  }, [outcome, asking, busy]);

  // The editor asked the question before this screen opened (Toni,
  // 2026-11-30: the question native, this screen only for the report): the
  // carry starts as soon as the calendars are known, once.
  const started = useRef(false);
  useEffect(() => {
    if (started.current || calendars == null) return;
    started.current = true;
    void carry();
  }, [calendars, carry]);

  return (
    <FormScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      accessibilityViewIsModal
    >
      <Text style={styles.heading} accessibilityRole="header">
        {t('dialogs.eventGroupCarry.title')}
      </Text>

      {/* Not a live region: every outcome is announced as it is set, doubts
          included, and on Android a live region's own reading of just this
          line cut that announcement off. Before an outcome it says the carry
          is under way. */}
      <Text
        ref={outcomeRef}
        style={outcome ? styles.warning : styles.intro}
        accessibilityRole="text"
        accessibilityLabel={outcome && outcomeSaid !== '' ? outcomeSaid : undefined}
      >
        {outcome
          ? outcome.kind === 'regroup'
            ? t('dialogs.eventGroupCarry.regroupFailed', { count: outcome.done })
            : outcome.kind === 'written'
              ? t('dialogs.eventGroupCarry.done', { count: outcome.done })
              : t('dialogs.eventGroupCarry.partly', {
                  done: outcome.done,
                  failed: outcome.failed
                    .map((target) => calendarName(target.calendar_id))
                    .join(', '),
                })
          : t('dialogs.eventGroupCarry.carrying')}
      </Text>

      {/* The copies it may not write, by their calendar, as the question
          named them. The copies that did not get the zone are the passes'
          notes below, as on the desktop. */}
      {outcome != null &&
        plan.skipped.map((target) => (
          <Text
            key={`skip ${target.calendar_id} ${target.event_id}`}
            style={styles.warning}
            accessibilityRole="text"
          >
            {t('dialogs.eventGroupCarry.skipped', {
              calendar: calendarName(target.calendar_id),
            })}
          </Text>
        ))}

      {/* The copies written whose series may show twice, one line each.
          Mirrors the desktop. */}
      {doubts.map((doubt) => (
        <Text key={doubt} style={styles.warning} accessibilityRole="text">
          {doubt}
        </Text>
      ))}

      {/* The copies that did not get the zone, had no occurrence there
          (K11) or from the cut on, or whose rule cannot move (193), as the
          passes said them: never offered again, so named here. Mirrors the
          desktop. */}
      {zoneNotes.map((note) => (
        <Text key={note} style={styles.warning} accessibilityRole="text">
          {note}
        </Text>
      ))}

      {/* Not a live region: the outcome line reads it with the outcome. */}
      {error != null && (
        <Text style={styles.error} accessibilityRole="text">
          {error}
        </Text>
      )}

      {/* The rest, tried again; nothing is left to try once no copy is
          outstanding. */}
      {outcome != null && outcome.kind !== 'written' && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.eventGroupCarry.retry')}
          accessibilityState={{ disabled: busy || !canRetry }}
          onPress={() => void carry()}
          style={styles.action}
        >
          <Text style={[styles.actionText, (busy || !canRetry) && styles.disabled]}>
            {t('dialogs.eventGroupCarry.retry')}
          </Text>
        </Pressable>
      )}

      {outcome != null && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.eventGroupCarry.dismiss')}
          onPress={leave}
          style={styles.action}
        >
          <Text style={styles.actionText}>{t('dialogs.eventGroupCarry.dismiss')}</Text>
        </Pressable>
      )}
    </FormScrollView>
  );
}


/** One copy, as a key: its calendar and its id. */
function targetKey(target: CarryTarget): string {
  return `${target.calendar_id}\u0000${target.event_id}`;
}

function sameTarget(a: CarryTarget, b: CarryTarget): boolean {
  return a.calendar_id === b.calendar_id && a.event_id === b.event_id;
}

function makeStyles(c: ThemeColors) {
  return StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 12 },
    heading: { fontSize: 20, fontWeight: '600', color: c.textPrimary },
    intro: { fontSize: 15, color: c.textPrimary },
    warning: { fontSize: 15, color: c.warning },
    error: { fontSize: 15, color: c.danger },
    action: {
      minHeight: 44,
      justifyContent: 'center',
      paddingHorizontal: 12,
      borderRadius: 8,
      backgroundColor: c.surfaceAlt,
    },
    actionText: { fontSize: 16, color: c.textPrimary },
    disabled: { color: c.textSecondary },
  });
}
