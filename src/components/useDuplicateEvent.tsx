import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import {
  eventMoveQuestion,
  type PreparedAnew,
  sayingWhenSlow,
  shownInNotice,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import type { CalendarEvent } from '../api/types';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { prepareWrite } from '../state/moveActions';
import { ConfirmDialog } from './ConfirmDialog';
import { duplicatedSentence, duplicateEvent, duplicateFailedSentence } from './duplicateActions';

/**
 * Ctrl+D on an appointment, for a view of the calendar: `duplicate` writes the
 * copy and says how it went, and asks first where the copy loses something of
 * the original — its changed occurrences, that it is cancelled (Toni,
 * 2026-12-22). `duplicateDialog` is that question and goes into the view's
 * JSX.
 */
export function useDuplicateEvent(): {
  duplicate: (event: CalendarEvent) => void;
  duplicateDialog: ReactNode;
} {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { calendars } = useCalendarStore();
  const { invalidateData, stepWriteWait } = useDialogState();
  const [asked, setAsked] = useState<{
    event: CalendarEvent;
    /** What was asked about is what is written. */
    prepared: PreparedAnew<CalendarEvent>;
    title: string;
    message: string;
    confirm: string;
  } | null>(null);
  // One at a time: a second Ctrl+D while the first still reads or writes would
  // write the series twice.
  const running = useRef(false);
  const shown = useRef(false);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);

  const run = useCallback(
    async (event: CalendarEvent, counted: PreparedAnew<CalendarEvent> | null) => {
      if (running.current) return;
      running.current = true;
      const calendar = calendars.find((c) => c.id === event.calendar_id);
      const failure = (err: unknown) => duplicateFailedSentence(err, event.title, t);
      try {
        const prepared =
          counted ??
          (await sayingWhenSlow(
            () => prepareWrite(event, { mode: 'duplicate', source: calendar, target: calendar }),
            () => announce(t('dialogs.event.readingSeries')),
          ));
        const ask =
          counted === null &&
          eventMoveQuestion(
            {
              target: calendar,
              source: calendar,
              reminders: null,
              loss: prepared.loss,
              mode: 'duplicate',
              invitation: null,
            },
            t,
          );
        if (ask) {
          // The view may be left by now, and nothing can ask there any more:
          // said, so the key press is never dropped in silence.
          if (shown.current) setAsked({ event, prepared, ...ask });
          else announce(t('actions.duplicateDropped', { title: event.title }));
          return;
        }
        const written = await duplicateEvent(event, {
          wait: stepWriteWait(failure),
          target: calendar,
          source: calendar,
          prepared,
        });
        // Written outside the view's own dialogs: re-read explicitly.
        invalidateData();
        announce(duplicatedSentence(written, t));
      } catch (err) {
        // A failure may have written: what may stand shows on the next read.
        invalidateData();
        // Said in the dialog already where it waited (210).
        if (!shownInNotice(err)) announce(failure(err));
      } finally {
        running.current = false;
      }
    },
    [announce, calendars, invalidateData, stepWriteWait, t],
  );

  const duplicate = useCallback(
    (event: CalendarEvent) => {
      // A calendar Aperio cannot write to takes no copy of its own appointment
      // either: said, and nothing written.
      if (calendars.find((c) => c.id === event.calendar_id)?.read_only === true) {
        announce(t('views.readOnlyCalendar.duplicateRefused', { title: event.title }));
        return;
      }
      void run(event, null);
    },
    [announce, calendars, run, t],
  );

  const duplicateDialog = asked && (
    <ConfirmDialog
      isOpen
      onClose={() => setAsked(null)}
      onConfirm={() => {
        // Once the question has handed the focus back: the write may open
        // "please wait".
        const { event, prepared } = asked;
        setAsked(null);
        requestAnimationFrame(() => requestAnimationFrame(() => void run(event, prepared)));
      }}
      title={asked.title}
      message={asked.message}
      confirmLabel={asked.confirm}
    />
  );
  return { duplicate, duplicateDialog };
}
