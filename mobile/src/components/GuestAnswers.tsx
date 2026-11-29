import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { guestAnswerText, occurrenceIsoOf, type GuestAnswer } from '@aperio/shared';

import { invitationGuestAnswers, type CalendarEvent } from '../api/calendar';
import { logLine } from '../api/logs';
import { ReadOnlyField } from './ReadOnlyField';

/**
 * "Guests' answers" of a meeting invited by file (DESIGN-invitation-file.md,
 * stage 6): each guest with what they answered, from the provider or from
 * what Aperio keeps — the core merges both. One field, one swipe, a guest per
 * line. Nothing for any other meeting, or one without guests. The desktop's
 * twin is `src/components/GuestAnswers.tsx`.
 */
export function GuestAnswers({
  event,
  occurrence = null,
}: {
  event: CalendarEvent;
  /** The occurrence the editor was opened on, by its slot: the editor holds
   *  the series row then (review round 7). */
  occurrence?: string | null;
}) {
  const { t } = useTranslation();
  const [answers, setAnswers] = useState<GuestAnswer[] | 'failed' | null>(null);
  const asks = event.invites_by_file === true && event.attendees.length > 0;

  useEffect(() => {
    if (!asks) {
      setAnswers(null);
      return;
    }
    let current = true;
    // An occurrence of the series, so what is kept for it counts (review
    // round 6).
    invitationGuestAnswers(event, occurrence ?? occurrenceIsoOf(event)).then(
      (read) => {
        if (current) setAnswers(read);
      },
      (err: unknown) => {
        void logLine('warn', `reading the guests' answers failed: ${String(err)}`);
        if (current) setAnswers('failed');
      },
    );
    return () => {
      current = false;
    };
    // The answers belong to the meeting as stored: its id and version.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [asks, event.id, event.etag, occurrence]);

  if (!asks || answers === null) return null;
  const label = t('dialogs.event.guestAnswers.legend');
  if (answers === 'failed') {
    return <ReadOnlyField label={label} value={t('dialogs.event.guestAnswers.loadFailed')} />;
  }
  if (answers.length === 0) return null;
  return (
    <ReadOnlyField
      label={label}
      value={answers.map((answer) => guestAnswerText(answer, t)).join('\n')}
    />
  );
}
