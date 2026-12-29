import { useTranslation } from 'react-i18next';

import { refreshFailures, say, type AccountFailure } from '@aperio/shared';

import { useKept } from './useKept';

/** Which accounts cannot be read at the moment. */
export const useRefreshFailures = (): readonly AccountFailure[] =>
  useKept(refreshFailures, 'all').value?.accounts ?? [];

/** One sentence for all of them, and where to read more; `null` where none fails. */
export function useRefreshBanner(): string | null {
  const { t, i18n } = useTranslation();
  const { value } = useKept(refreshFailures, 'all');
  if (value === undefined || value.banner.length === 0) return null;
  return `${say(value.banner, t, i18n.language)} ${t('mobile.refreshErrors.details')}`;
}
