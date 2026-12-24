import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { answerTargetId, codeOf, eventWriteErrorMessage, seenToAnswer } from '@aperio/shared';
import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { respondToEvent } from '../api/client';
import type { AttendeeStatus, CalendarEvent } from '../api/types';
import { resolveCalendarUserEmail } from '../state/currentUserEmail';
import { withWaiting } from '../state/waitingWords';

/** The three respondable statuses, in the order we render the buttons. */
const RESPONSE_ACTIONS: AttendeeStatus[] = [
  'accepted',
  'tentative',
  'declined',
];

/** Lower-case, `mailto:`-stripped form for comparing addresses. */
function normalizeEmail(value: string | null | undefined): string {
  if (!value) return '';
  return value.trim().replace(/^mailto:/i, '').toLowerCase();
}

export interface EventRsvpProps {
  event: CalendarEvent;
  /** The scope the editor was opened on: an answer goes to that one
   *  occurrence or to the series, never to the series for one occurrence. */
  scope?: 'series' | 'occurrence' | 'this_and_future' | null;
  /** Called after a successful response so the host can refresh + close. */
  onResponded: () => void;
}

/**
 * RSVP affordance for an existing meeting (DESIGN.md §7.3). Shown only
 * when the event carries per-attendee response data (external,
 * scheduling-capable providers):
 *
 *  - If the connected account's user is a **non-organizer attendee**,
 *    renders Accept / Tentative / Decline buttons with the current
 *    status pressed.
 *  - If the user is the **organizer**, renders read-only per-attendee
 *    status chips.
 *
 * "Who am I" comes from `calendarCurrentUserEmail`; when it's unknown
 * (local/iCal, or a provider that can't report it) the component
 * renders nothing.
 */
export function EventRsvp({ event, scope, onResponded }: EventRsvpProps) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const responses = event.attendee_responses ?? [];

  const [myEmail, setMyEmail] = useState<string | null>(null);
  const [pending, setPending] = useState<AttendeeStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  // The answer this dialog just sent. The event in hand is the row the view
  // passed in, and a locked invitation stays open after answering (77a), so
  // without this the pressed button would still say the old answer and a
  // second press would send it again.
  const [answered, setAnswered] = useState<AttendeeStatus | null>(null);

  useEffect(() => {
    let cancelled = false;
    if (responses.length === 0) {
      setMyEmail(null);
      return;
    }
    resolveCalendarUserEmail(event.calendar_id)
      .then((email) => {
        if (!cancelled) setMyEmail(email);
      })
      .catch(() => {
        if (!cancelled) setMyEmail(null);
      });
    return () => {
      cancelled = true;
    };
  }, [event.calendar_id, responses.length]);

  if (responses.length === 0) return null;

  const me = normalizeEmail(myEmail);
  if (!me) return null;
  const isOrganizer = normalizeEmail(event.organizer) === me;
  const myResponse = responses.find((r) => normalizeEmail(r.email) === me);

  // Organizer view: read-only per-attendee status chips.
  if (isOrganizer) {
    return (
      <div className="rsvp">
        <span className="form__label">
          {t('dialogs.event.rsvp.attendeeStatusLabel')}
        </span>
        <ul className="rsvp__chips">
          {responses.map((r) => (
            <li key={r.email} className={`rsvp__chip rsvp__chip--${r.status}`}>
              <span className="rsvp__chip-name">{r.name ?? r.email}</span>
              <span className="rsvp__chip-status">
                {t(`dialogs.event.rsvp.status.${r.status}`)}
              </span>
            </li>
          ))}
        </ul>
      </div>
    );
  }

  // Only a (non-organizer) attendee can respond.
  if (!myResponse) return null;

  // What the answer goes to: the one occurrence or the series, as opened.
  const target = answerTargetId(event, scope);
  if (target == null) {
    return (
      <div className="rsvp">
        <span className="form__label">{t('dialogs.event.rsvp.yourResponseLabel')}</span>
        <FocusableNote className="form__hint">
          {t('dialogs.event.rsvp.followingNotAnswerable')}
        </FocusableNote>
      </div>
    );
  }
  const oneOccurrence = target !== answerTargetId(event, 'series');

  const respond = async (status: AttendeeStatus) => {
    setPending(status);
    setError(null);
    try {
      const seen = seenToAnswer(event, scope);
      const { event: shown, outcome } = await respondToEvent(
        event.calendar_id,
        target,
        status,
        seen,
      );
      setAnswered(status);
      const said = outcome === 'sent' ? 'responded' : 'answered';
      const sentence = t(`dialogs.event.rsvp.${said}`, {
        status: t(`dialogs.event.rsvp.status.${status}`),
      });
      // Something else of the event may wait still: that is no word about the answer.
      const waits = outcome === 'waits';
      announce(waits ? await withWaiting(sentence, [shown], t) : sentence);
      onResponded();
    } catch (err) {
      // A calendar that cannot answer one occurrence refuses; the series is
      // never answered instead.
      const unsupported = codeOf(err) === 'unsupported';
      setError(
        oneOccurrence && unsupported
          ? t('dialogs.event.rsvp.occurrenceUnsupported')
          : eventWriteErrorMessage(err, t),
      );
    } finally {
      setPending(null);
    }
  };

  return (
    <div className="rsvp">
      <span className="form__label">
        {t('dialogs.event.rsvp.yourResponseLabel')}
      </span>
      <div
        className="rsvp__buttons"
        role="group"
        aria-label={t('dialogs.event.rsvp.yourResponseLabel')}
      >
        {RESPONSE_ACTIONS.map((status) => {
          const current = (answered ?? myResponse.status) === status;
          return (
            <button
              key={status}
              type="button"
              className={`rsvp__button rsvp__button--${status}${
                current ? ' rsvp__button--current' : ''
              }`}
              aria-pressed={current}
              // aria-disabled (not native disabled): natively disabling the
              // focused RSVP button blurs focus to <body> for the whole request
              // and strands it there when the response fails. Keep it focusable;
              // guard re-entry so a second click while pending is a no-op.
              aria-disabled={pending !== null || undefined}
              aria-busy={pending === status || undefined}
              onClick={() => {
                if (pending === null) void respond(status);
              }}
            >
              {t(`dialogs.event.rsvp.action.${status}`)}
            </button>
          );
        })}
      </div>
      {error && (
        <p className="form__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
