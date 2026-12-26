import { useTranslation } from 'react-i18next';

import type { CalendarEvent } from '../api/types';
import { useCancellationChoice } from '../state/useCancellationChoice';
import { useMeetingToo } from '../state/useMeetingToo';
import { ConfirmDialog } from './ConfirmDialog';

/**
 * The confirmation before a view deletes a whole event (the Delete key in the
 * Week, Day, Month and Agenda views), by the rule the editor, the chip menu
 * and the mobile delete share (`useCancellationChoice`, decisions 70a, 80a):
 *
 * - a plain event, someone else's meeting, a local calendar: "Delete X? This
 *   cannot be undone.";
 * - a meeting the account organizes, on a provider that can delete silently:
 *   "Cancel meeting" (the attendees are notified) or "Remove without
 *   notifying";
 * - a provider that cancels it for the attendees whatever the request says
 *   (iCloud, Microsoft 365): the sentence that says who informs them, and one
 *   button that cancels;
 * - an event whose own resource keeps the server out of its scheduling
 *   (`scheduling_silenced`, RFC 6638): a plain delete, plus the sentence that
 *   nobody will hear of it (decision 98).
 *
 * An event with a meeting Aperio can delete asks in the same dialog whether that goes
 * too (`useMeetingToo`).
 *
 * Where the menu entry already said whether the attendees are told (`tellGuests`), only
 * that is offered, and not asked again.
 *
 * `onDelete` gets whether to send the cancellations, and whether the meeting goes.
 */
export function DeleteEventConfirm({
  event,
  tellGuests,
  onClose,
  onDelete,
}: {
  event: CalendarEvent | null;
  tellGuests?: boolean;
  onClose: () => void;
  onDelete: (event: CalendarEvent, sendCancellations: boolean, withMeeting: boolean) => void;
}) {
  const { t } = useTranslation();
  const { offersChoice, alwaysNotifies, silent, declines, sentence } =
    useCancellationChoice(event);
  const meeting = useMeetingToo(event);
  const title = event?.title ?? '';
  const tells = offersChoice ? (tellGuests ?? true) : alwaysNotifies;
  const isOpenChoice = offersChoice && tellGuests === undefined;
  return (
    <ConfirmDialog
      isOpen={event !== null && meeting.asked}
      onClose={onClose}
      onConfirm={() => {
        if (event) onDelete(event, tells, meeting.also);
      }}
      choice={meeting.choice}
      title={t(tells ? 'dialogs.event.cancelChoice.title' : 'dialogs.confirm.deleteEventTitle')}
      message={
        alwaysNotifies
          ? t('dialogs.event.cancelChoice.alwaysMessage', {
              title,
              sentence: t(sentence.key, sentence.values),
            })
          : isOpenChoice
            ? t('dialogs.event.cancelChoice.message', { title })
            : // Deleting the account's copy of someone else's meeting is an
              // answer to the organizer, so the dialog says so (83b) — and
              // where the server may not send, that nobody hears of it (98).
              `${t('dialogs.confirm.deleteEventMessage', { title })}${
                declines || silent ? ` ${t(sentence.key, sentence.values)}` : ''
              }`
      }
      confirmLabel={
        tells
          ? t('dialogs.event.cancelChoice.cancelMeeting')
          : offersChoice
            ? t('dialogs.event.cancelChoice.removeSilently')
            : declines
              ? t('dialogs.event.deleteAndDecline')
              : undefined
      }
      extraActions={
        isOpenChoice
          ? [
              {
                label: t('dialogs.event.cancelChoice.removeSilently'),
                onClick: () => {
                  if (event) onDelete(event, false, meeting.also);
                },
                danger: true,
              },
            ]
          : undefined
      }
    />
  );
}
