import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  acting,
  askedBetween,
  replyAddressOffers,
  say,
  type InvitationOffered,
  type Message,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { sendInvitationMail } from '../api/client';
import { useQuestions } from '../state/useQuestions';
import { useReplyAddress } from '../state/useReplyAddress';
import { Modal } from './Modal';
import { TitleSuggestBox } from './TitleSuggestBox';

/**
 * Sending an invitation as a file (DESIGN-invitation-file.md): after a save or a deletion
 * that has something to tell the guests, or because you ask for it. The core says what it is
 * about, asks where somebody gets a mail of their own, and writes the files; the desktop's
 * Rust side hands them to the mail program. "Reply to" is where the answers come back to: the
 * calendar's own setting, changeable for this one mail.
 */
export function SendInvitationDialog({
  isOpen,
  onClose,
  offered,
}: {
  isOpen: boolean;
  onClose: () => void;
  offered: InvitationOffered;
}) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const words = (message: Message) => say(message, t, language);
  const announce = useAnnouncer();
  const messageId = useId();
  const sendRef = useRef<HTMLButtonElement>(null);
  const { address, known } = useReplyAddress(offered.mail.event.calendar_id);
  /** What is typed; `null` until something is. */
  const [typed, setTyped] = useState<string | null>(null);
  const replyTo = typed ?? address?.first ?? '';
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { begin, questionDialog } = useQuestions();
  const { asked } = useMemo(() => acting(t, language), [t, language]);
  // Some mail programs keep the hand-over open until their window closes. An answer that
  // comes after the dialog was left closes nothing: it would be whatever is on top by then.
  const isLeft = useRef(false);
  useEffect(() => {
    isLeft.current = false;
    return () => {
      isLeft.current = true;
    };
  }, []);
  useEffect(() => {
    if (isOpen) queueMicrotask(() => sendRef.current?.focus());
  }, [isOpen]);

  const send = async () => {
    const asker = busy ? null : begin();
    if (asker === null) return;
    setError(null);
    setBusy(true);
    const told = await asked(
      (said) => sendInvitationMail(offered.mail, replyTo, said),
      askedBetween(asker, setBusy),
    );
    const hasGone = told !== null && told.stands !== 'nothing';
    if (hasGone) announce(told.said);
    if (isLeft.current) return;
    setBusy(false);
    if (hasGone) onClose();
    else if (told !== null) setError(told.said);
  };

  return (
    <>
      <Modal
        isOpen={isOpen}
        onClose={onClose}
        title={words(offered.title)}
        className="modal--confirm"
        dismissOnBackdrop={false}
      >
        <p id={messageId} className="form__message">
          {words(offered.question)}
        </p>
        <FocusableNote className="form__hint">{words(offered.how)}</FocusableNote>
        <TitleSuggestBox
          label={t('dialogs.sendInvitation.replyTo')}
          value={replyTo}
          onChange={setTyped}
          options={replyAddressOffers(known, replyTo).map((it) => ({ id: it, title: it }))}
          onAccept={setTyped}
          speech={{
            popupLabel: t('dialogs.sendInvitation.knownAddresses'),
            count: (n) => t('dialogs.sendInvitation.knownCount', { count: n }),
            applied: (it) => t('dialogs.sendInvitation.addressTaken', { address: it }),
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
            onClick={onClose}
            className="form__action"
            aria-describedby={messageId}
          >
            {words(offered.leave)}
          </button>
          <button
            ref={sendRef}
            type="button"
            onClick={() => void send()}
            className="form__action form__action--primary"
            aria-describedby={messageId}
            aria-disabled={busy || undefined}
          >
            {words(offered.send)}
          </button>
        </div>
      </Modal>
      {questionDialog}
    </>
  );
}
