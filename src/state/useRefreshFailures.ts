import { useMemo } from 'react';
import { refreshFailures, type AccountFailure } from '@aperio/shared';

import { useKept } from './useKept';

/** Which accounts cannot be read at the moment, by their id. */
export function useRefreshFailures(): ReadonlyMap<string, AccountFailure> {
  const { value } = useKept(refreshFailures, 'all');
  return useMemo(
    () => new Map(value?.accounts.map((account) => [account.account_id, account])),
    [value],
  );
}
