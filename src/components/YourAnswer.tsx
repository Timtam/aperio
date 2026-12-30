import { useState } from 'react';
import { useTranslation } from 'react-i18next';

import {
  answerInvitation,
  say,
  type EventForm,
  type EventFormOn,
  type Sentence,
  type YourAnswer as Yours,
} from '@aperio/shared';
import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import type { AttendeeStatus } from '../api/types';

export interface YourAnswerProps {
  yours: Yours;
  on: Extract<EventFormOn, { opens: 'stored' }>;
  /** How much of the series is meant. */
  scope: EventForm['scope'];
  /** Why that cannot be answered. */
  note: string | null;
  onAnswered: () => void;
}

/** Your answer to the invitation that is open: yes, maybe or no (DESIGN.md §7.3). */
export function YourAnswer({ yours, on, scope, note, onAnswered }: YourAnswerProps) {
  const { t, i18n } = useTranslation();
  const words = (said: Sentence) => say([said], t, i18n.language);
  const announce = useAnnouncer();
  // An editor that stays open holds the event as it was before.
  const [given, setGiven] = useState(yours.given);
  const [sending, setSending] = useState<AttendeeStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const label = words(yours.label);

  const give = async (answer: AttendeeStatus) => {
    if (sending !== null) return;
    setSending(answer);
    setError(null);
    const { said, stands } = await answerInvitation(on, scope, answer, t, i18n.language);
    setSending(null);
    if (stands === 'nothing') {
      setError(said);
      return;
    }
    setGiven(answer);
    announce(said);
    onAnswered();
  };

  return (
    <div className="rsvp">
      <span className="form__label">{label}</span>
      {note ? (
        <FocusableNote className="form__hint">{note}</FocusableNote>
      ) : (
        <div className="rsvp__buttons" role="group" aria-label={label}>
          {yours.offered.map(({ answer, label }) => (
            <button
              key={answer}
              type="button"
              className={`rsvp__button${answer === given ? ' rsvp__button--current' : ''}`}
              aria-pressed={answer === given}
              // A button that is really disabled loses the focus.
              aria-disabled={sending !== null || undefined}
              aria-busy={sending === answer || undefined}
              onClick={() => void give(answer)}
            >
              {words(label)}
            </button>
          ))}
        </div>
      )}
      {error && (
        <p className="form__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
