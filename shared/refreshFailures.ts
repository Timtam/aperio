// What cannot be read of the accounts at the moment, as the host tells it
// (`host_core::refresh_failures`): one copy for everybody who shows it.

import { coreDoor } from './core';
import type { AccountFailure } from './generated/AccountFailure';
import type { PassEnd } from './generated/PassEnd';
import type { RefreshFailures } from './generated/RefreshFailures';
import { hostCall } from './hostCall';
import { onHostEvent } from './hostEvents';
import { kept } from './kept';

export type { CacheRefreshStatus } from './generated/CacheRefreshStatus';
export type { AccountFailure, PassEnd, RefreshFailures };

/** What cannot be read, under the one key there is. */
export const refreshFailures = kept((_: string) => hostCall('refresh_failures'), {
  follow: (again) => onHostEvent('refresh_failures', () => again()),
});

/** What to say as a pass over the accounts ends, for whoever says it then. */
export const refreshEnd = (): Promise<PassEnd> =>
  hostCall('refresh_end', { language: coreDoor().languageTag() });
