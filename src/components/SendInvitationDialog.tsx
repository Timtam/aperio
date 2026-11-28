import { useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  isMailAddress,
  isSeriesOccurrence,
  replyAddressOffers,
  seriesIdOf,
  type InvitationOffer,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { getEventById, sendInvitationMail } from '../api/client';
import type { CalendarEvent } from '../api/types';
import { useReplyAddress } from '../state/useReplyAddress';
import { Modal } from './Modal';
import { TitleSuggestBox } from './TitleSuggestBox';

/**
 * Sending an invitation as a file (DESIGN-invitation-file.md, E2, E9, E11):
 * after a save that has something to tell the guests (`offer`), or from the
 * editor and the context menu (`'menu'`). The file goes to the mail program
 * as a new mail, with the guests as recipients and the title as subject; the
 * user writes the text there. "Reply to" is the address the answers come
 * back to: the calendar's own setting, changeable for this one mail.
 */
export function SendInvitationDialog({
  isOpen,
  onClose,
  event,
  offer,
}: {
  isOpen: boolean;
  onClose: () => void;
  event: CalendarEvent;
  offer: InvitationOffer | 'menu';
}) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const messageId = useId();
  const sendRef = useRef<HTMLButtonElement>(null);
  const { initial, known, rememberUsed } = useReplyAddress(event.calendar_id);
  const [replyTo, setReplyTo] = useState('');
  const [touched, setTouched] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Whether this dialog is still the one on screen. Some mail programs keep
  // the hand-off open until their compose window closes; an answer that
  // comes back after the user left must close nothing, or it would close
  // whatever dialog is on top by then (review round 1, finding 10).
  const live = useRef(true);
  useEffect(
    () => () => {
      live.current = false;
    },
    [],
  );
  const leave = () => {
    live.current = false;
    onClose();
  };

  useEffect(() => {
    if (initial != null && !touched) setReplyTo(initial);
  }, [initial, touched]);
  useEffect(() => {
    if (!isOpen) return;
    queueMicrotask(() => sendRef.current?.focus());
  }, [isOpen]);

  const count = event.attendees.length;
  const update = offer === 'update';
  const message = t(
    update ? 'dialogs.sendInvitation.askUpdate' : 'dialogs.sendInvitation.ask',
    { title: event.title, count },
  );

  const send = async () => {
    if (busy) return;
    const address = replyTo.trim();
    if (!isMailAddress(address)) {
      setError(t('dialogs.sendInvitation.replyToInvalid'));
      return;
    }
    setError(null);
    setBusy(true);
    try {
      // An occurrence stands for its series: the file invites to the whole
      // of it, under the series' UID.
      const whole = isSeriesOccurrence(event)
        ? ((await getEventById(seriesIdOf(event), event.calendar_id)) ?? event)
        : event;
      const sent = await sendInvitationMail({
        event: whole,
        replyTo: address,
        subject: whole.title,
      });
      await rememberUsed(address);
      announce(
        sent.kind === 'handed'
          ? t('dialogs.sendInvitation.handed')
          : sent.kind === 'abandoned'
            ? t('dialogs.sendInvitation.abandoned')
            : t('dialogs.sendInvitation.saved', { path: sent.path }),
      );
      if (live.current) onClose();
    } catch (err) {
      if (!live.current) return;
      const code = (err as { code?: string } | null)?.code;
      setError(
        code === 'invitation_no_uid'
          ? t('dialogs.sendInvitation.noUid')
          : code === 'invitation_no_attendees'
            ? t('dialogs.sendInvitation.noAttendees')
            : t('dialogs.sendInvitation.failed', {
                message: (err as { message?: string } | null)?.message ?? String(err),
              }),
      );
    } finally {
      if (live.current) setBusy(false);
    }
  };

  const offers = replyAddressOffers(known, replyTo).map((address) => ({
    id: address,
    title: address,
  }));

  return (
    <Modal
      isOpen={isOpen}
      onClose={leave}
      title={t(update ? 'dialogs.sendInvitation.updateTitle' : 'dialogs.sendInvitation.title')}
      className="modal--confirm"
      dismissOnBackdrop={false}
    >
      <p id={messageId} className="form__message">
        {message}
      </p>
      <FocusableNote className="form__hint">{t('dialogs.sendInvitation.how')}</FocusableNote>
      <TitleSuggestBox
        label={t('dialogs.sendInvitation.replyTo')}
        value={replyTo}
        onChange={(next) => {
          setTouched(true);
          setReplyTo(next);
        }}
        options={offers}
        onAccept={(id) => {
          setTouched(true);
          setReplyTo(id);
        }}
        speech={{
          popupLabel: t('dialogs.sendInvitation.knownAddresses'),
          count: (n) => t('dialogs.sendInvitation.knownCount', { count: n }),
          applied: (address) => t('dialogs.sendInvitation.addressTaken', { address }),
        }}
      />
      {error && (
        <p className="form__error" role="alert">
          {error}
        </p>
      )}
      <div className="form__actions">
        <button
          type="button"
          onClick={leave}
          className="form__action"
          aria-describedby={messageId}
        >
          {offer === 'menu' ? t('dialogs.confirm.cancel') : t('dialogs.sendInvitation.later')}
        </button>
        <button
          ref={sendRef}
          type="button"
          onClick={() => void send()}
          className="form__action form__action--primary"
          aria-describedby={messageId}
          aria-disabled={busy || undefined}
        >
          {t('dialogs.sendInvitation.send')}
        </button>
      </div>
    </Modal>
  );
}
