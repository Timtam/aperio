import { useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import type { CalendarEvent } from '../api/types';
import { useCancellationChoice } from '../state/useCancellationChoice';
import { useMeetingToo } from '../state/useMeetingToo';
import { ChoiceField } from './ChoiceField';
import { Modal } from './Modal';

/**
 * "Delete this occurrence / this and all following / the whole series" dialog for
 * the keyboard shortcut path in the calendar views.
 *
 * When the event is a meeting the connected account ORGANIZES (attendees on a
 * scheduling-capable provider, via `useCancellationChoice`), a **Notify
 * attendees / Remove without notifying** radio group sits above the scope
 * buttons (default: notify) — so the notify choice is made once, transparently,
 * and each scope button applies it. A provider that cancels for the attendees
 * whatever it is asked (iCloud, Microsoft 365) gets no choice: the message
 * says who informs them (decision 80a), and every scope notifies. Attendee
 * copies / non-meetings / local events show the scope buttons alone (silent).
 *
 * A series with a meeting Aperio can delete gets a checkbox after that, whether the
 * meeting goes too, and names the scopes it counts for: a date takes only a meeting of
 * its own (`useMeetingToo`).
 *
 * The first of these choices takes the initial focus: it does no harm, and is heard
 * before the scope buttons. Without one, Cancel does.
 */
export interface DeleteEventScopeDialogProps {
  isOpen: boolean;
  onClose: () => void;
  /** Event title shown inside the prompt. */
  title: string;
  /** The event being removed — drives the organizer/attendee notify choice. */
  event: CalendarEvent | null;
  /** What the menu entry already said of the attendees: the choice starts there. */
  tellGuests?: boolean;
  /** Drop just this occurrence; `sendCancellations` emails attendees, `withMeeting`
   *  deletes a meeting of its own too. */
  onOccurrence: (sendCancellations: boolean, withMeeting: boolean) => void;
  /** Drop this occurrence and every later one (truncate the series);
   *  `sendCancellations` emails attendees. `withMeeting` counts where that leaves
   *  nothing of the series. */
  onThisAndFuture: (sendCancellations: boolean, withMeeting: boolean) => void;
  /** Drop the whole series; `sendCancellations` emails attendees, `withMeeting`
   *  deletes its meeting too. */
  onSeries: (sendCancellations: boolean, withMeeting: boolean) => void;
}

export function DeleteEventScopeDialog({
  isOpen: wanted,
  onClose,
  title,
  event,
  tellGuests = true,
  onOccurrence,
  onThisAndFuture,
  onSeries,
}: DeleteEventScopeDialogProps) {
  const { t } = useTranslation();
  const { offersChoice, alwaysNotifies, silent, declines, sentence } =
    useCancellationChoice(event);
  const meeting = useMeetingToo(wanted ? event : null, 'asked');
  const isOpen = wanted && (event === null || meeting.asked);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const notifyRef = useRef<HTMLInputElement>(null);
  const silentRef = useRef<HTMLInputElement>(null);
  const meetingRef = useRef<HTMLInputElement>(null);
  const messageId = useId();
  // Live mirror of offersChoice so the open-focus effect can read the value AT
  // OPEN without depending on it (which would re-run and move focus if the
  // event changed while the dialog is open).
  const offersChoiceRef = useRef(offersChoice);
  offersChoiceRef.current = offersChoice;

  const startRef = useRef(tellGuests);
  startRef.current = tellGuests;

  // Notify default = on (the common intent when cancelling a meeting you own).
  const [notify, setNotify] = useState(tellGuests);
  useEffect(() => {
    if (isOpen) setNotify(startRef.current);
  }, [isOpen]);

  // Focus ONCE per open — the first choice there is (non-destructive), else
  // Cancel; never a scope (delete) button. Keyed on isOpen only (reads
  // the ref), so a change while open never yanks focus.
  useEffect(() => {
    if (!isOpen) return;
    queueMicrotask(() => {
      if (offersChoiceRef.current) (startRef.current ? notifyRef : silentRef).current?.focus();
      else (meetingRef.current ?? cancelRef.current)?.focus();
    });
  }, [isOpen]);

  const run = (fn: (send: boolean, withMeeting: boolean) => void) => {
    fn(offersChoice ? notify : alwaysNotifies, meeting.also);
    onClose();
  };

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('dialogs.deleteScope.title')}
      className="modal--confirm modal--confirm-wide"
      dismissOnBackdrop={false}
      // The message names WHICH event is being deleted; the generic title does
      // not. As a static <p> in the role="application" body it was unreachable
      // to NVDA — wire it as the dialog's aria-describedby so it is read in the
      // open announcement.
      describedById={messageId}
    >
      <p id={messageId} className="form__message">
        {t(
          offersChoice
            ? 'dialogs.deleteScope.organizerMessage'
            : 'dialogs.deleteScope.message',
          { title },
        )}
        {(alwaysNotifies || declines || silent) && ` ${t(sentence.key, sentence.values)}`}
      </p>
      {offersChoice && (
        <fieldset className="form__field">
          <legend className="form__label">
            {t('dialogs.deleteScope.notifyLegend')}
          </legend>
          <label className="form__field form__field--inline">
            <input
              ref={notifyRef}
              type="radio"
              name="delete-scope-notify"
              checked={notify}
              onChange={() => setNotify(true)}
            />
            <span>{t('dialogs.deleteScope.notifyAttendees')}</span>
          </label>
          <label className="form__field form__field--inline">
            <input
              ref={silentRef}
              type="radio"
              name="delete-scope-notify"
              checked={!notify}
              onChange={() => setNotify(false)}
            />
            <span>{t('dialogs.deleteScope.notifySilent')}</span>
          </label>
        </fieldset>
      )}
      {meeting.choice && <ChoiceField choice={meeting.choice} inputRef={meetingRef} />}
      <div className="form__actions form__actions--stacked">
        <button
          ref={cancelRef}
          type="button"
          onClick={onClose}
          className="form__action"
        >
          {t('dialogs.deleteScope.cancel')}
        </button>
        <button
          type="button"
          onClick={() => run(onOccurrence)}
          className="form__action form__action--danger"
        >
          {t('dialogs.deleteScope.occurrence')}
        </button>
        {/* Ending someone else's series early would rewrite its rule, which
            the provider refuses (77a): a button that can only fail is not
            offered. */}
        {!declines && (
          <button
            type="button"
            onClick={() => run(onThisAndFuture)}
            className="form__action form__action--danger"
          >
            {t('dialogs.deleteScope.thisAndFuture')}
          </button>
        )}
        <button
          type="button"
          onClick={() => run(onSeries)}
          className="form__action form__action--danger"
        >
          {t('dialogs.deleteScope.series')}
        </button>
      </div>
    </Modal>
  );
}
