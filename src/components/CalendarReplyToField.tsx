import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { errorMessage, isMailAddress, replyAddressOffers, setForCalendar } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useCalendarSettings } from '../state/useCalendarSettings';
import { useReplyAddress } from '../state/useReplyAddress';
import { TitleSuggestBox } from './TitleSuggestBox';

/**
 * Where the answers to this calendar's invitations sent as a file go
 * (DESIGN-invitation-file.md, E9) — edited where the calendar is, beside its
 * signature. Empty means the account's own address. A synced
 * setting; the send dialog opens with it and can change it
 * for one mail. Saved when the field is left.
 */
export function CalendarReplyToField({ calendarId }: { calendarId: string }) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { address, known } = useReplyAddress(calendarId);
  const own = address?.own ?? null;
  const { value: settings } = useCalendarSettings(calendarId);
  const stored = settings?.reply_to ?? '';
  const [value, setValue] = useState('');
  const [error, setError] = useState<string | null>(null);
  useEffect(() => setValue(stored), [stored]);

  const save = async () => {
    const next = value.trim();
    if (next === stored) {
      setError(null);
      return;
    }
    if (next !== '' && !isMailAddress(next)) {
      setError(t('dialogs.sendInvitation.replyToInvalid'));
      return;
    }
    setError(null);
    try {
      await setForCalendar(calendarId, { set: 'reply_to', to: next || null });
      announce(
        t('dialogs.settings.calendars.replyToSaved', {
          address: next || own || t('dialogs.settings.calendars.replyToAccount'),
        }),
      );
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  return (
    <div onBlur={() => void save()}>
      <TitleSuggestBox
        label={t('dialogs.settings.calendars.replyTo')}
        value={value}
        onChange={setValue}
        options={replyAddressOffers(known, value).map((address) => ({
          id: address,
          title: address,
        }))}
        onAccept={(id) => setValue(id)}
        speech={{
          popupLabel: t('dialogs.sendInvitation.knownAddresses'),
          count: (n) => t('dialogs.sendInvitation.knownCount', { count: n }),
          applied: (address) => t('dialogs.sendInvitation.addressTaken', { address }),
        }}
      />
      <p className="form__hint">
        {own
          ? t('dialogs.settings.calendars.replyToHint', { address: own })
          : t('dialogs.settings.calendars.replyToHintNoAccount')}
      </p>
      {error && (
        <p className="form__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
