import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import { duplicateAnew, duplicateFailedSentence, type DuplicateQuestion } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import type { CalendarEvent } from '../api/types';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { moveOrCopyEvent, prepareWrite } from '../state/moveActions';
import { withWaiting } from '../state/waitingWords';
import { ConfirmDialog } from './ConfirmDialog';

/**
 * Ctrl+D on an appointment, for a view of the calendar: `duplicate` writes the
 * copy and says how it went, and asks first where the copy loses something of
 * the original — its changed occurrences, that it is cancelled (Toni,
 * 2026-12-22). `duplicateDialog` is that question and goes into the view's
 * JSX. The flow is `duplicateAnew`, which the phone runs too.
 */
export function useDuplicateEvent(): {
  duplicate: (event: CalendarEvent) => void;
  duplicateDialog: ReactNode;
} {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { calendars } = useCalendarStore();
  const { invalidateData, readWait, stepWriteWait } = useDialogState();
  const [asked, setAsked] = useState<{
    question: DuplicateQuestion;
    answer: (yes: boolean) => void;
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

  const duplicate = useCallback(
    (event: CalendarEvent) => {
      if (running.current) return;
      running.current = true;
      const calendar = calendars.find((c) => c.id === event.calendar_id);
      const failure = (err: unknown) => duplicateFailedSentence(err, event.title, t);
      void duplicateAnew<CalendarEvent>(event, calendar, {
        t,
        prepare: (row, as) => readWait(failure)(() => prepareWrite(row, as)),
        // The view may be left by now, and nothing can ask there any more.
        ask: (question) =>
          shown.current
            ? new Promise((answer) => setAsked({ question, answer }))
            : Promise.resolve(null),
        copy: (row, prepared) =>
          moveOrCopyEvent(row, prepared.row.calendar_id, 'copy', 'series', {
            wait: stepWriteWait(failure),
            target: calendar,
            source: calendar,
            prepared,
          }),
        reload: invalidateData,
        landed: async (sentence, created) => announce(await withWaiting(sentence, [created], t)),
        failed: (sentence) => announce(sentence),
      }).finally(() => {
        running.current = false;
      });
    },
    [announce, calendars, invalidateData, readWait, stepWriteWait, t],
  );

  const duplicateDialog = asked && (
    <ConfirmDialog
      isOpen
      onClose={() => setAsked(null)}
      onCancel={() => asked.answer(false)}
      onConfirm={() => {
        // Once the question has handed the focus back: the write may open
        // "please wait".
        const { answer } = asked;
        requestAnimationFrame(() => requestAnimationFrame(() => answer(true)));
      }}
      title={asked.question.title}
      message={asked.question.message}
      confirmLabel={asked.question.confirm}
    />
  );
  return { duplicate, duplicateDialog };
}
