import { useState } from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { useDateFormat } from '../intl/dateFormat';
import { useSyncActions } from '../state/useSyncActions';
import { Modal } from './Modal';

/**
 * This device was away for so long that the others compacted the dataset without it
 * (DESIGN.md §19.10). It is brought up to date from there; what was changed here meanwhile
 * still goes to the others with the next round. Whoever closes the dialog is asked again
 * after the next one.
 */
export interface SyncStaleResumeDialogProps {
  isOpen: boolean;
  onClose: () => void;
  /** RFC3339 timestamp of the snapshot the dialog should
   *  reference — surfaced so the user understands which point in
   *  time the local data will jump back to. */
  snapshotAt: string;
}

export function SyncStaleResumeDialog({
  isOpen,
  onClose,
  snapshotAt,
}: SyncStaleResumeDialogProps) {
  const { t } = useTranslation();
  const fmt = useDateFormat();
  const announce = useAnnouncer();
  const actions = useSyncActions();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const snapshotLabel = (() => {
    try {
      return fmt.format(new Date(snapshotAt), 'PPPp');
    } catch {
      return snapshotAt;
    }
  })();

  const onConfirm = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    const { said, stands } = await actions.resume();
    setBusy(false);
    if (stands === 'nothing') {
      setError(said);
      return;
    }
    announce(said);
    onClose();
  };

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('syncStaleResume.title')}
      className="sync-stale-resume"
      // Single forward action; users shouldn't dismiss by
      // backdrop click and skip the conscious gesture. They can
      // still Escape if they want to defer.
      dismissOnBackdrop={false}
    >
      <FocusableNote className="sync-stale-resume__body">
        {t('syncStaleResume.body', { time: snapshotLabel })}
      </FocusableNote>
      <FocusableNote className="sync-stale-resume__merge-hint">
        {t('syncStaleResume.mergeHint')}
      </FocusableNote>
      {error && (
        <p className="sync-stale-resume__error" role="alert">
          {error}
        </p>
      )}
      <div className="sync-stale-resume__actions">
        <button
          type="button"
          onClick={() => void onConfirm()}
          aria-disabled={busy}
          aria-busy={busy}
        >
          {busy
            ? t('syncStaleResume.applying')
            : t('syncStaleResume.actionContinue')}
        </button>
      </div>
    </Modal>
  );
}
