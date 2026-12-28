import { useCallback, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import {
  deletionsBackSentence,
  eventWriteErrorMessage,
  exceptionsLossOf,
  invitationLocked,
  isSeriesOccurrence,
  type MoveCopyScope,
  originalKeptSentence,
  SeriesNotLoadedError,
  type ShiftRefusal,
} from '@aperio/shared';

import { useAnnouncer } from '../../a11y/announcerContext';
import type { Calendar, CalendarEvent } from '../../api/types';
import { useDateFormat } from '../../intl/dateFormat';
import { useCalendarStore } from '../../state/calendarStoreContext';
import { useDialogState } from '../../state/dialogStateContext';
import {
  CalendarReadOnlyError,
  InvitationLockedError,
  moveEventToSlot,
  OriginalKeptError,
  SeriesShiftRefusedError,
} from '../../state/moveActions';
import { withWaiting } from '../../state/waitingWords';
import { useExceptionsLossQuestion } from '../ExceptionsLossQuestion';
import { MoveEventScopeDialog } from '../MoveEventScopeDialog';
import { clockAt } from './clockAt';
import { dayDropSentence, withLandedAfter } from './dayDropSentence';

/** An event let go on a day, and in the hour grid on a time of it. */
interface EventDrop {
  event: CalendarEvent;
  dayKey: string;
  /** The minute of the day, or `null` for a move to the day alone: a month cell, the
   *  all-day lane, a list without hours. */
  minute: number | null;
}

/**
 * An event dropped on a day, or on a time of it, in the day, week and month planners.
 *
 * `dropEvent` moves it there. A series asks the §7.5 question first ("only this
 * occurrence / whole series"), as a drag cannot say which was meant, and the day and
 * the time are kept across the question, so that the answer lands where the user
 * dropped it. What does not move is said before anything is asked: someone else's
 * meeting (77a), an event of a calendar Aperio cannot write to. `eventDropDialogs` are
 * the questions; the view renders them once.
 *
 * The person dropped it: whatever becomes of it is said, never only logged.
 */
export function useEventDrop(calendarById: ReadonlyMap<string, Calendar>): {
  dropEvent: (event: CalendarEvent, dayKey: string, minute: number | null) => void;
  eventDropDialogs: ReactNode;
} {
  const { t, i18n } = useTranslation();
  const fmt = useDateFormat();
  const announce = useAnnouncer();
  const { invalidateData } = useDialogState();
  const { calendars } = useCalendarStore();
  const { ask: askLoss, dialog: lossDialog } = useExceptionsLossQuestion();
  const [asked, setAsked] = useState<
    | (EventDrop & {
        /** Why moving the whole series was refused, when it was. */
        refused?: ShiftRefusal;
      })
    | null
  >(null);

  const perform = useCallback(
    async (
      drop: EventDrop,
      scope: MoveCopyScope,
      /** The yes to the question a refused move asked (decision 250). */
      acceptsLoss = false,
    ) => {
      const { event: ev, dayKey, minute } = drop;
      const calendar = calendarById.get(ev.calendar_id);
      // Where the dragged row's start landed (K1).
      let landed: string | undefined;
      // A drop on a day also names a time of day that moved on this device (K1, K6);
      // one in the grid named the time itself.
      const alsoLanded = (said: string) =>
        minute === null ? withLandedAfter(said, ev, dayKey, landed, fmt, t) : said;
      try {
        let saved: CalendarEvent | undefined;
        const moved = await moveEventToSlot(ev, dayKey, minute, scope, calendar, {
          onSaved: (event) => {
            saved = event;
          },
          onLanded: (start) => {
            landed = start;
          },
          acceptsLoss,
          calendar,
        });
        if (!moved) return; // dropped back where it was — nothing to announce
        // Deleted occurrences of the series that came back with it (decision
        // 253) are said in place of the plain move.
        const back = deletionsBackSentence(saved, ev.title, i18n.language, t);
        let said: string;
        if (back !== null) said = alsoLanded(back);
        else if (minute === null || ev.all_day) said = dayDropSentence(ev, dayKey, landed, fmt, t);
        else {
          said = t('views.eventMovedToTime', {
            title: ev.title,
            date: fmt.format(new Date(`${dayKey}T00:00:00`), 'PPP'),
            time: clockAt(minute, dayKey, fmt),
          });
        }
        announce(await withWaiting(said, [saved], t));
        invalidateData();
      } catch (err) {
        if (err instanceof CalendarReadOnlyError) {
          announce(t('views.readOnlyCalendar.moveRefused', { title: ev.title }));
          return;
        }
        if (err instanceof InvitationLockedError) {
          announce(t('dialogs.event.invitation.moveRefused', { title: ev.title }));
          return;
        }
        if (err instanceof SeriesShiftRefusedError) {
          if (isSeriesOccurrence(ev)) {
            // Ask again, offering only this occurrence.
            setAsked({ ...drop, refused: err.reason });
          } else {
            // The series' own row has no single occurrence to move instead.
            announce(
              t('dialogs.moveScope.refusedAnnouncement', {
                title: ev.title,
                reason: t(`dialogs.moveScope.refusal.${err.reason}`),
              }),
            );
          }
          return;
        }
        if (err instanceof SeriesNotLoadedError) {
          announce(t('dialogs.moveScope.seriesLoadFailed', { title: ev.title }));
          return;
        }
        if (err instanceof OriginalKeptError) {
          // The copy stands at the new slot; the one it left is still in its
          // series (277).
          invalidateData();
          const nameOf = (id: string) => calendars.find((c) => c.id === id)?.name;
          announce(
            alsoLanded(
              originalKeptSentence([err.detached], nameOf, t) ?? eventWriteErrorMessage(err, t),
            ),
          );
          return;
        }
        // A move that would drop occurrences of the series asks, after the
        // scope question, in a dialog of its own (decision 250); yes moves it
        // again with the consent, on that write only. A view the user has
        // left cannot ask, and says the sentence below.
        const loss = exceptionsLossOf(err);
        const yes = () => void perform(drop, scope, true);
        if (loss && !acceptsLoss && askLoss(loss, ev.title, yes)) return;
        // A move that failed may have landed in part — a carved-out copy
        // stands — so the grid reads again (decision 277).
        invalidateData();
        // In words, a provider's refusal included (decisions 243-253: a move
        // that would drop occurrences of the series says what and how many).
        announce(alsoLanded(eventWriteErrorMessage(err, t)));
      }
    },
    [announce, t, i18n.language, fmt, invalidateData, calendarById, calendars, askLoss],
  );

  const dropEvent = useCallback(
    (event: CalendarEvent, dayKey: string, minute: number | null) => {
      const calendar = calendarById.get(event.calendar_id);
      if (calendar?.read_only === true) {
        announce(t('views.readOnlyCalendar.moveRefused', { title: event.title }));
      } else if (invitationLocked(calendar, event)) {
        announce(t('dialogs.event.invitation.moveRefused', { title: event.title }));
      } else if (isSeriesOccurrence(event) || event.recurrence?.rrule) {
        setAsked({ event, dayKey, minute });
      } else {
        void perform({ event, dayKey, minute }, 'series');
      }
    },
    [calendarById, announce, t, perform],
  );

  const eventDropDialogs = (
    <>
      <MoveEventScopeDialog
        isOpen={asked !== null}
        onClose={() => setAsked(null)}
        title={asked?.event.title ?? ''}
        refused={asked?.refused ?? null}
        onOccurrence={() => {
          if (asked) void perform(asked, 'occurrence');
        }}
        onSeries={() => {
          if (asked) void perform(asked, 'series');
        }}
      />
      {lossDialog}
    </>
  );

  return { dropEvent, eventDropDialogs };
}
