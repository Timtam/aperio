import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import {
  carryOfferFor,
  carryOfferText,
  carryPass,
  carryTargetKey,
  carryZonesNamed,
  exceptionsLossSentences,
  NOTHING_CARRIED,
  planCarry,
  type CarriedSoFar,
  type CarryableFields,
  type CarryOutcome,
  type CarryPass,
  type CarryScope,
  type CarryTarget,
  type CopyZonesAsked,
  type EventGroup,
  type FutureCopiesAsked,
  type NewGroupMember,
  type OccurrenceCopiesAsked,
  type ZoneCarry,
  type ZoneMove,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import {
  detachOccurrence,
  eventGroupsForEvents,
  getEventById,
  getSeriesRows,
  groupEvents,
  splitSeries,
  ungroupEvent,
  updateEvent,
} from '../api/client';
import { useCalendarStore } from '../state/calendarStoreContext';
import { withWaiting } from '../state/waitingWords';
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
  /** What the passes so far came to, which a retry goes on from. */
  const [soFar, setSoFar] = useState<CarriedSoFar>(NOTHING_CARRIED);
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
    asked: CarryPass['asked'];
    said: string;
    rest: string;
  } | null>(null);
  /** Whether the question was answered with yes: the confirm dialog closes
   *  after its yes as after Cancel, and only Cancel says the pass's report. */
  const lossYes = useRef(false);
  const closeRef = useRef<HTMLButtonElement>(null);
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
    setSoFar(NOTHING_CARRIED);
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
  const targets = soFar.pending ?? offer?.targets ?? plan.targets;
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
        wait,
        hold,
        stillOpen: () => open.current,
        failed: setError,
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
        calendars,
        language: i18n.language,
        t,
      },
      soFar,
      { only, consent, earlier },
    );
    onChanged?.();
    if (!open.current) {
      // Closed before the pass ended: a copy that may now show twice, or that
      // did not get the zone, is still said, as nothing else will.
      if (pass.closed) announce(pass.closed);
      return;
    }
    setSoFar(pass.soFar);
    setBusy(false);
    if (pass.outcome) setOutcome(pass.outcome);
    if (pass.asked.length > 0) {
      lossYes.current = false;
      setLossAsk({
        asked: pass.asked,
        said: `${pass.sentence}${pass.rest}`,
        rest: pass.rest,
      });
      return;
    }
    // The last failure is an alert of its own here.
    announce(`${pass.sentence}${pass.tail}`);
    if (!pass.outcome) onClose();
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
          {outcome.sentence}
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

      {/* The copies of somebody else's invitation, which the pass found. */}
      {soFar.foreign.map((target) => (
        <FocusableNote
          key={`foreign ${target.calendar_id} ${target.event_id}`}
          className="form__hint form__hint--warning"
        >
          {t('dialogs.eventGroupCarry.skippedInvitation', {
            calendar: calendarName(target.calendar_id),
          })}
        </FocusableNote>
      ))}

      {/* The copies written whose series may show twice. Each is its own
          note, so the list is read one copy at a time. */}
      {soFar.doubts.map((doubt) => (
        <FocusableNote key={doubt} className="form__hint form__hint--warning">
          {doubt}
        </FocusableNote>
      ))}

      {/* The copies that did not get the zone, had no occurrence there
          (K11) or from the cut on, or whose rule cannot move (193), as the
          passes said them: never offered again, so named here. */}
      {soFar.zoneNotes.map((note) => (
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
          void carry(only, new Set(only.map(carryTargetKey)), lossAsk.rest);
        }}
      />
    )}
    </>
  );
}
