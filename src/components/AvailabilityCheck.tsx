import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { readFailureSentence, say } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { checkAvailability } from '../api/client';
import type { Availability, EventTimes } from '../api/types';

/** Asks whether the guests of an event are free while it takes place, and says who is not. */
export function AvailabilityCheck({
  calendarId,
  guests,
  takesPlace,
}: {
  calendarId: string;
  guests: string[];
  /** None while a time cannot be read. */
  takesPlace: EventTimes | null;
}) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const [answer, setAnswer] = useState<Availability | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [isAsking, setIsAsking] = useState(false);

  // An answer is about the guests and the times it was asked for.
  const asked = JSON.stringify([calendarId, guests, takesPlace]);
  const isAskedNow = useRef(asked);
  isAskedNow.current = asked;
  useEffect(() => {
    setAnswer(null);
    setError(null);
  }, [asked]);

  const check = async () => {
    if (isAsking) return;
    if (takesPlace === null) {
      setError(t('dialogs.event.dateInvalid'));
      return;
    }
    setIsAsking(true);
    setError(null);
    try {
      const { start, end } = takesPlace;
      const found = await checkAvailability(calendarId, guests, start, end);
      if (isAskedNow.current !== asked) return;
      setAnswer(found);
      announce(say(found.said, t, i18n.language));
    } catch (err) {
      if (isAskedNow.current !== asked) return;
      // The answer before goes: "All attendees are free" must never stand beside a check that
      // failed (decision 273).
      setAnswer(null);
      setError(readFailureSentence('dialogs.event.availability.failed', err, t));
    } finally {
      setIsAsking(false);
    }
  };

  return (
    <div className="form__field availability">
      <button
        type="button"
        className="form__action availability__check"
        onClick={() => void check()}
        // Not disabled, which would drop the focus to the page.
        aria-disabled={isAsking || undefined}
      >
        {t(`dialogs.event.availability.${isAsking ? 'checking' : 'check'}`)}
      </button>
      {error && (
        <p className="form__error" role="alert">
          {error}
        </p>
      )}
      {answer && (
        <div className="availability__results">
          <p className="availability__summary">{say(answer.said, t, i18n.language)}</p>
          <ul className="availability__list">
            {answer.guests.map(({ email, busy }) => {
              const state = busy ? 'busy' : 'free';
              return (
                <li key={email} className={`availability__item availability__item--${state}`}>
                  <span className="availability__email">{email}</span>
                  <span className="availability__status">
                    {t(`dialogs.event.availability.${state}`)}
                  </span>
                </li>
              );
            })}
          </ul>
        </div>
      )}
    </div>
  );
}
