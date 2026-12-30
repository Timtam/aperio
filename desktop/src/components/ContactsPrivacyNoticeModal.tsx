import { useRef } from 'react';
import { useTranslation } from 'react-i18next';

import { noticeWords, type PrivacyNotice } from '@aperio/shared';

import { FocusableNote } from '../a11y/FocusableNote';
import { Modal } from './Modal';

/**
 * What Aperio keeps of contacts (DESIGN.md §10.6), shown once after the first account that
 * brings some; the core says when, and what (`host_core::account_actions`). It stays to be
 * read in the contacts settings.
 *
 * There is only one button: the account is there already, so a cancel would mislead.
 * Whoever wants out removes it in the same panel.
 *
 * The first focus is on the text, not on the button: it is there to be read.
 */
export function ContactsPrivacyNoticeModal({
  notice,
  onClose,
}: {
  notice: PrivacyNotice;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const startRef = useRef<HTMLParagraphElement>(null);
  const { title, lines, link, close } = noticeWords(notice, t, i18n.language);

  return (
    <Modal
      isOpen
      onClose={onClose}
      title={title}
      className="modal--confirm"
      dismissOnBackdrop={false}
      initialFocusRef={startRef}
    >
      {/* Every line is a stop of its own: the dialog is an application, where text that
          cannot be focused is not read. */}
      <div className="form">
        {lines.map((line, index) => (
          <FocusableNote key={index} ref={index === 0 ? startRef : undefined}>
            {line}
          </FocusableNote>
        ))}
        {link && (
          <p>
            <a href={link.url} target="_blank" rel="noreferrer noopener">
              {link.label}
            </a>
          </p>
        )}
      </div>
      <div className="form__actions">
        <button
          type="button"
          className="form__action form__action--primary"
          onClick={onClose}
        >
          {close}
        </button>
      </div>
    </Modal>
  );
}
