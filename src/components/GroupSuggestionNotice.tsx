import { useState } from 'react';
import { useTranslation } from 'react-i18next';

import { answerLookAlike, type LookAlike, say } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';

/**
 * "These two look like the same appointment — are they?"
 * (`DESIGN-event-groups.md`, Stufe 3.)
 *
 * ONE row, above the day, and only when there is something to ask. It is the
 * whole proactive surface of the feature, and its size is the point: an offer
 * that cannot be dismissed for good is a daily interruption, and for a
 * screen-reader user it is one more thing to walk past every morning before
 * reaching the actual day.
 *
 * So both answers are final. **Group** makes the group; **Not the same** is
 * remembered (migration 0037) and the pair is never offered again — on any
 * device, because the record syncs.
 *
 * Nothing is decided by Aperio: the row states what it noticed and waits.
 */
export function GroupSuggestionNotice({ pair }: { pair: LookAlike | undefined }) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const { calendars } = useCalendarStore();
  const { invalidateData } = useDialogState();
  const [busy, setBusy] = useState(false);

  if (pair === undefined) return null;
  const [first, second] = pair;
  const calendarName = (id: string) => calendars.find((c) => c.id === id)?.name ?? id;

  const answer = async (same: boolean) => {
    if (busy) return;
    setBusy(true);
    try {
      announce(say(await answerLookAlike(pair, same), t, i18n.language));
      invalidateData();
    } catch {
      announce(t('views.groupSuggestion.failed'));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="day-suggestion" aria-label={t('views.groupSuggestion.title')}>
      <FocusableNote className="form__message">
        {t('views.groupSuggestion.message', {
          title: first.title,
          first: calendarName(first.calendar_id),
          second: calendarName(second.calendar_id),
        })}
      </FocusableNote>
      <div className="form__actions">
        <button
          type="button"
          className="form__action form__action--primary"
          onClick={() => void answer(true)}
          aria-disabled={busy || undefined}
        >
          {t('views.groupSuggestion.accept')}
        </button>
        <button
          type="button"
          className="form__action"
          onClick={() => void answer(false)}
          aria-disabled={busy || undefined}
        >
          {t('views.groupSuggestion.refuse')}
        </button>
      </div>
    </section>
  );
}
