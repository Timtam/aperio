import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { errorMessageText, syncErrorText } from '@aperio/shared';

/** The stable code a sync failure carries, as the host answered it (`hostCall`). */
export function syncErrorCode(err: unknown): string | null {
  if (err && typeof err === 'object' && 'code' in err) {
    const code = (err as { code?: unknown }).code;
    if (typeof code === 'string' && code.length > 0) return code;
  }
  return null;
}

/** A sync failure in the user's words where there are some ({@link syncErrorText}), otherwise
 *  in the engine's own, as the desktop says it. */
export function useSyncErrorMessage(): (err: unknown) => string {
  const { t } = useTranslation();
  return useCallback(
    (err: unknown) => syncErrorText(syncErrorCode(err), errorMessageText(err), t),
    [t],
  );
}
