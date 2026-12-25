import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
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
  carryPass,
  carryTargetKey,
  carryZonesNamed,
  exceptionsLossSentences,
  NOTHING_CARRIED,
  planCarry,
  type CarriedSoFar,
  type CarryOutcome,
  type CarryTarget,
} from '@aperio/shared';

import {
  detachOccurrence,
  getEventById,
  getSeriesRows,
  listCalendars,
  splitSeries,
  updateEvent,
  type Calendar,
} from '../api/calendar';
import { eventGroupsForEvents, groupEvents, ungroupEvent } from '../api/eventGroups';
import { FormScrollView } from '../components/FormScrollView';
import { useCancelHeader } from '../components/useCancelHeader';
import type { RootStackScreenProps } from '../navigation/types';
import { askNative } from '../components/askNative';
import { carryOfferOf } from '../state/carryOffer';
import { holdStepWriteWait, stepWriteWait } from '../state/stepWriteWait';
import { withWaiting } from '../state/waitingWords';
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
  /** What the passes so far came to, which a retry goes on from. */
  const [soFar, setSoFar] = useState<CarriedSoFar>(NOTHING_CARRIED);
  /** Whether the question about copies whose series would lose occurrences
   *  (decision 251) is open: it has the cursor until it is answered. */
  const [asking, setAsking] = useState(false);
  /** The outcome line, which takes the cursor whenever a pass ends with an
   *  outcome, as the desktop's outcome note does, and what it then reads: the
   *  outcome, the last failure and this pass's doubts, in one utterance. */
  const outcomeRef = useRef<TextInstance>(null);
  const [outcomeSaid, setOutcomeSaid] = useState('');
  const carryRef = useRef<
    (only?: readonly CarryTarget[], consent?: ReadonlySet<string>, earlier?: string) => Promise<void>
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
  const targets = soFar.pending ?? offer?.targets ?? plan.targets;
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
    only?: readonly CarryTarget[],
    consent?: ReadonlySet<string>,
    earlier?: string,
  ) => {
    if (busy) return;
    setBusy(true);
    // The failure on screen belongs to a copy a pass of the yes does not
    // write again: it stays.
    if (!only) setError(null);
    const pass = await carryPass(
      {
        getEventById,
        getSeriesRows,
        updateEvent,
        detachOccurrence,
        splitSeries,
        ungroupEvent,
        eventGroupsForEvents,
        groupEvents,
        withWaiting,
        wait: stepWriteWait,
        hold: holdStepWriteWait,
        stillOpen: () => alive.current,
        failed: (sentence) => {
          if (alive.current) setError(sentence);
        },
      },
      {
        groupId: group.id,
        scope,
        occurrence: occurrence ?? null,
        successor: successor ?? null,
        plan,
        targets: offer?.targets ?? plan.targets,
        before,
        after,
        zoneMove,
        zoneOffered: offer !== null,
        copyZones,
        occurrences,
        future,
        zonesTo,
        calendars: calendars ?? [],
        language: i18n.language,
        t,
      },
      soFar,
      { only, consent, earlier },
    );
    if (!alive.current) {
      // Gone before the pass ended: a copy that may now show twice, or that
      // did not get the zone, is still said, as nothing else will.
      if (pass.closed) AccessibilityInfo.announceForAccessibility(pass.closed);
      return;
    }
    setSoFar(pass.soFar);
    setBusy(false);
    if (!pass.outcome) {
      AccessibilityInfo.announceForAccessibility(`${pass.sentence}${pass.tail}`);
      leave();
      return;
    }
    // Said by the outcome line that takes the cursor, the last failure
    // included: a second utterance in the same frame would cut the first off,
    // and a queued announcement is queued on iOS only.
    setOutcomeSaid(`${pass.sentence}${pass.rest}`);
    setOutcome(pass.outcome);
    if (pass.asked.length === 0) return;
    // The outcome line waits for the answer: after Cancel it takes the cursor;
    // a yes says this pass's rest with the next pass's outcome.
    setAsking(true);
    // A native alert (Toni, 2026-11-30), above this sheet.
    void askNative(
      {
        title: t('dialogs.event.exceptionsLoss.title'),
        message: t('dialogs.eventGroupCarry.lossMessage', {
          count: pass.asked.length,
          copies: pass.asked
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
      const these = pass.asked.map(({ target }) => target);
      void carryRef.current(these, new Set(these.map(carryTargetKey)), pass.rest);
    });
  }, [
    busy,
    calendars,
    soFar,
    offer,
    zoneMove,
    copyZones,
    occurrences,
    future,
    zonesTo,
    successor,
    group.id,
    plan,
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
        {outcome ? outcome.sentence : t('dialogs.eventGroupCarry.carrying')}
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

      {/* The copies of somebody else's invitation, which the pass found. */}
      {soFar.foreign.map((target) => (
        <Text
          key={`foreign ${target.calendar_id} ${target.event_id}`}
          style={styles.warning}
          accessibilityRole="text"
        >
          {t('dialogs.eventGroupCarry.skippedInvitation', {
            calendar: calendarName(target.calendar_id),
          })}
        </Text>
      ))}

      {/* The copies written whose series may show twice, one line each.
          Mirrors the desktop. */}
      {soFar.doubts.map((doubt) => (
        <Text key={doubt} style={styles.warning} accessibilityRole="text">
          {doubt}
        </Text>
      ))}

      {/* The copies that did not get the zone, had no occurrence there
          (K11) or from the cut on, or whose rule cannot move (193), as the
          passes said them: never offered again, so named here. Mirrors the
          desktop. */}
      {soFar.zoneNotes.map((note) => (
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
