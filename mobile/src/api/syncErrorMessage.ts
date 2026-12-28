import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { errorMessageText, syncErrorText } from '@aperio/shared';

/**
 * The stable code a sync failure carries across the FFI boundary.
 *
 * Expo surfaces a `CodedException` (Android) / an `Exception` with a `code` (iOS) as
 * `error.code`, and the native modules re-throw `StoreError::Sync` as one.
 */
export function syncErrorCode(err: unknown): string | null {
  if (err && typeof err === 'object' && 'code' in err) {
    const code = (err as { code?: unknown }).code;
    if (typeof code === 'string' && code.length > 0) return code;
  }
  return null;
}

/** A sync failure in the user's words ({@link syncErrorText}), as the desktop says it, and
 *  without Expo's English sentence in front of the engine's. */
export function useSyncErrorMessage(): (err: unknown) => string {
  const { t } = useTranslation();
  return useCallback(
    (err: unknown) => syncErrorText(syncErrorCode(err), errorMessageText(err), t),
    [t],
  );
}
