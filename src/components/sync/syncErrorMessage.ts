import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { syncErrorText } from '@aperio/shared';

import { isCommandError } from '../../api/client';

/** A sync failure in the user's words ({@link syncErrorText}); the forms and the panel say it
 *  alike. */
export function useSyncErrorMessage(): (err: unknown) => string {
  const { t } = useTranslation();
  return useCallback(
    (err: unknown): string => {
      if (isCommandError(err)) return syncErrorText(err.code, err.message, t);
      return err instanceof Error ? err.message : String(err);
    },
    [t],
  );
}
