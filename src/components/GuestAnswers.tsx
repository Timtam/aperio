import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { guestAnswerText, occurrenceIsoOf, type GuestAnswer } from '@aperio/shared';
import { FocusableNote } from '../a11y/FocusableNote';
import { invitationGuestAnswers } from '../api/client';
import type { CalendarEvent } from '../api/types';

/**
 * "Guests' answers" of a meeting invited by file (DESIGN-invitation-file.md,
 * stage 6): each guest with what they answered, from the provider or from
 * what Aperio keeps — the core merges both. One note, one stop: in the
 * dialog's focus mode a list would be read item by item or not at all.
 * Nothing for any other meeting, or one without guests.
 */
export function GuestAnswers({ event }: { event: CalendarEvent }) {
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
    invitationGuestAnswers(event, occurrenceIsoOf(event)).then(
      (read) => current && setAnswers(read),
      (err) => {
        // eslint-disable-next-line no-console
        console.warn("reading the guests' answers failed", err);
        if (current) setAnswers('failed');
      },
    );
    return () => {
      current = false;
    };
    // The answers belong to the meeting as stored: its id and version.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [asks, event.id, event.etag]);

  if (!asks || answers === null) return null;
  if (answers === 'failed') {
    return (
      <FocusableNote className="form__hint form__hint--warning">
        {t('dialogs.event.guestAnswers.loadFailed')}
      </FocusableNote>
    );
  }
  if (answers.length === 0) return null;
  const rows = answers.map((answer) => guestAnswerText(answer, t));
  return (
    <FocusableNote className="form__hint">
      {`${t('dialogs.event.guestAnswers.legend')}: ${rows.join('; ')}.`}
    </FocusableNote>
  );
}
