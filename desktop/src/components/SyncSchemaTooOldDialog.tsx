import { useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { say, type Message } from '@aperio/shared';

import { FocusableNote } from '../a11y/FocusableNote';
import { Modal } from './Modal';

const RELEASES_URL = 'https://github.com/Timtam/Aperio/releases';

/**
 * The notice that this device needs a newer Aperio before it syncs again (DESIGN.md
 * §19.13). It opens once by itself, and from the badge in the status bar. "Jetzt
 * aktualisieren" opens the releases in the browser, there is no updater in the app (§21);
 * "Offline fortfahren" closes it, and nothing is synced until the update.
 */
export function SyncSchemaTooOldDialog({
  isOpen,
  onClose,
  outdated,
}: {
  isOpen: boolean;
  onClose: () => void;
  /** What the core says of it. */
  outdated: Message;
}) {
  const { t, i18n } = useTranslation();
  const noteRef = useRef<HTMLParagraphElement>(null);

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('syncSchemaTooOld.title')}
      className="sync-schema-too-old"
      dismissOnBackdrop={false}
      // Not on the button: Enter pressed by habit must not open a browser before what
      // the dialog wants was heard.
      initialFocusRef={noteRef}
    >
      {/* The body is an application, where plain text is out of a screen reader's reach. */}
      <FocusableNote ref={noteRef}>{say(outdated, t, i18n.language)}</FocusableNote>
      <div className="sync-schema-too-old__actions">
        <button type="button" onClick={() => window.open(RELEASES_URL, '_blank')}>
          {t('syncSchemaTooOld.actionUpdate')}
        </button>
        <button type="button" onClick={onClose}>
          {t('syncSchemaTooOld.actionOffline')}
        </button>
      </div>
    </Modal>
  );
}
