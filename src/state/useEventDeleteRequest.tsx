import { useCallback, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import {
  eventWriteErrorMessage,
  isSeriesOccurrence,
  occurrenceIsoOf,
  seriesIdOf,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import type { Calendar, CalendarEvent } from '../api/types';
import { DeleteEventConfirm } from '../components/DeleteEventConfirm';
import { DeleteEventScopeDialog } from '../components/DeleteEventScopeDialog';
import { useDialogState } from './dialogStateContext';
import {
  deleteEventByUser,
  deleteThisAndFuture,
  skipOccurrenceByUser,
} from './eventDeletion';
import { deletedOrWaiting, followingDeletedOrWaiting } from './waitingWords';

/**
 * Deleting an event in the agenda, day, week and month views: the Delete key, and the
 * chip menu where it has to ask first (83b).
 *
 * `requestDelete` asks, with what a menu entry already said of its guests (`tellGuests`).
 * An event in a calendar Aperio cannot write to is said and nothing is asked: editor and
 * menu offer no Delete there. `eventDeleteDialogs` are the questions; the view renders
 * them once.
 */
export function useEventDeleteRequest(
  calendarById: ReadonlyMap<string, Pick<Calendar, 'read_only'>>,
): {
  requestDelete: (event: CalendarEvent, tellGuests?: boolean) => void;
  eventDeleteDialogs: ReactNode;
} {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const { invalidateData } = useDialogState();
  const [confirmTarget, setConfirmTarget] = useState<CalendarEvent | null>(null);
  const [scopeTarget, setScopeTarget] = useState<CalendarEvent | null>(null);
  const [tellGuests, setTellGuests] = useState<boolean>();

  const performDelete = useCallback(
    async (
      ev: CalendarEvent,
      scope: 'occurrence' | 'this_and_future' | 'series',
      sendCancellations = false,
      withMeeting = false,
    ) => {
      const said = (cancelled: string, deleted: string) =>
        t(sendCancellations ? cancelled : deleted, { title: ev.title });
      try {
        const occIso = occurrenceIsoOf(ev);
        if (scope === 'occurrence' && occIso) {
          const kept = await skipOccurrenceByUser(
            seriesIdOf(ev),
            occIso,
            ev.calendar_id,
            sendCancellations,
            ev,
            { withMeeting },
          );
          const gone = said(
            'dialogs.event.occurrenceCancelled',
            'dialogs.event.occurrenceDeleted',
          );
          announce(await deletedOrWaiting(gone, kept, t));
        } else if (scope === 'this_and_future' && occIso) {
          const done = await deleteThisAndFuture(ev, occIso, sendCancellations, withMeeting);
          announce(
            await followingDeletedOrWaiting(done, ev.title, sendCancellations, t, i18n.language),
          );
        } else {
          const kept = await deleteEventByUser(
            seriesIdOf(ev),
            ev.calendar_id,
            sendCancellations,
            { withMeeting },
          );
          const gone = said('dialogs.event.meetingCancelled', 'dialogs.event.deleted');
          announce(await deletedOrWaiting(gone, kept, t));
        }
        // The questions are local view state, so their close doesn't run
        // through DialogState — bump explicitly.
        invalidateData();
      } catch (err) {
        // A delete that failed may have landed in part — a series cut short —
        // so the view reads again (decision 277).
        invalidateData();
        // In words, as the editors say it: a provider's refusal included, such
        // as a cut on a clock Aperio cannot read (decision 256).
        announce(eventWriteErrorMessage(err, t));
      }
    },
    [announce, t, i18n.language, invalidateData],
  );

  const requestDelete = useCallback(
    (ev: CalendarEvent, tell?: boolean) => {
      if (calendarById.get(ev.calendar_id)?.read_only === true) {
        announce(t('views.readOnlyCalendar.deleteRefused', { title: ev.title }));
        return;
      }
      setTellGuests(tell);
      // Only an EXPANDED occurrence has a specific instance to delete, so only it
      // gets the occurrence-vs-series choice. A recurring MASTER row (e.g. an
      // unparseable RRULE that couldn't be expanded) has no single occurrence —
      // offering "this occurrence" there would fall through to a full-series
      // delete — so it takes the plain confirm (which deletes the series).
      if (isSeriesOccurrence(ev)) {
        setScopeTarget(ev);
      } else {
        setConfirmTarget(ev);
      }
    },
    [calendarById, announce, t],
  );

  const eventDeleteDialogs = (
    <>
      <DeleteEventConfirm
        event={confirmTarget}
        tellGuests={tellGuests}
        onClose={() => setConfirmTarget(null)}
        onDelete={(ev, send, withMeeting) => void performDelete(ev, 'series', send, withMeeting)}
      />
      <DeleteEventScopeDialog
        isOpen={scopeTarget !== null}
        onClose={() => setScopeTarget(null)}
        title={scopeTarget?.title ?? ''}
        event={scopeTarget}
        tellGuests={tellGuests}
        onOccurrence={(send, withMeeting) => {
          if (scopeTarget) void performDelete(scopeTarget, 'occurrence', send, withMeeting);
        }}
        onThisAndFuture={(send, withMeeting) => {
          if (scopeTarget) void performDelete(scopeTarget, 'this_and_future', send, withMeeting);
        }}
        onSeries={(send, withMeeting) => {
          if (scopeTarget) void performDelete(scopeTarget, 'series', send, withMeeting);
        }}
      />
    </>
  );

  return { requestDelete, eventDeleteDialogs };
}
