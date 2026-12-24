import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useTranslation } from 'react-i18next';

import { quitApp, quitQuestionReady } from '../api/client';
import { ConfirmDialog } from './ConfirmDialog';

/** The backend's event: Aperio was about to quit, with this many changes still
 *  to send (`src-tauri/src/quit.rs`). */
const QUIT_QUESTION_EVENT = 'quit-question';

/**
 * Quitting while changes still wait is asked about, once: nothing is sent
 * while Aperio does not run (`DESIGN-write-operations.md`, F6). The backend
 * decides whether to ask, for every way of quitting, and holds the quitting
 * back until the answer. Mounted once at the app's root.
 */
export function QuitQuestion() {
  const { t } = useTranslation();
  const [waiting, setWaiting] = useState(0);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen<number>(QUIT_QUESTION_EVENT, ({ payload }) => setWaiting(payload)).then(
      async (stop) => {
        if (disposed) {
          stop();
          return;
        }
        unlisten = stop;
        // Until this arrives Aperio quits without asking, so a window that
        // cannot ask never keeps it open.
        await quitQuestionReady(true).catch(() => {});
      },
      () => {},
    );
    return () => {
      disposed = true;
      unlisten?.();
      void quitQuestionReady(false).catch(() => {});
    };
  }, []);

  return (
    <ConfirmDialog
      isOpen={waiting > 0}
      onClose={() => setWaiting(0)}
      onConfirm={() => void quitApp()}
      title={t('pendingChanges.quitTitle')}
      message={t('pendingChanges.quitMessage', { count: waiting })}
      confirmLabel={t('pendingChanges.quit')}
    />
  );
}
