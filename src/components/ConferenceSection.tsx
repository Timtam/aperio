import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import { conferenceShown, say, type Sentence } from '@aperio/shared';

import { FocusableNote } from '../a11y/FocusableNote';
import { useAnnouncer } from '../a11y/announcerContext';
import { isCommandError, openExternalUrl } from '../api/client';

/**
 * The meeting an event has, whoever made it: its button to join, and what somebody needs to
 * get in. Nothing where there is none.
 *
 * Each detail is a stop of its own: a number and a password in one text are read out as one
 * run-on sentence, and a password is what someone needs to hear letter by letter.
 */
export function ConferenceSection({
  location,
  description,
}: {
  location: string;
  description: string;
}) {
  const { t, i18n } = useTranslation();
  const words = (said: Sentence) => say([said], t, i18n.language);
  const announce = useAnnouncer();
  const conference = useMemo(
    () => conferenceShown(location, description),
    [location, description],
  );
  if (!conference) return null;

  const open = async () => {
    try {
      await openExternalUrl(conference.url);
    } catch (err) {
      const message = isCommandError(err) ? err.message : String(err);
      announce(t('conferencing.openFailed', { message }));
    }
  };

  return (
    <section className="conference" aria-label={t('conferencing.label')}>
      <button
        type="button"
        className="conference__join form__action form__action--primary"
        onClick={open}
      >
        {words(conference.join)}
      </button>
      {conference.details.map(({ line }, at) => (
        <FocusableNote key={at} className="conference__detail">
          {words(line)}
        </FocusableNote>
      ))}
    </section>
  );
}
