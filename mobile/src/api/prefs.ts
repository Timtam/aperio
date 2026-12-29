// What a frontend keeps by a key of its own: texts, on this device alone. What you
// set, for Aperio or for a calendar, the core knows by name (`settings`,
// `calendarSettings` in `@aperio/shared`).

import { hostCall } from '@aperio/shared';

/** Read a preference's raw string value, or null when unset. */
export const getUserPref = (key: string): Promise<string | null> =>
  hostCall('get_user_pref', { key });

/** Upsert a preference's raw string value. A whitelisted key also syncs. */
export const setUserPref = (key: string, value: string): Promise<void> =>
  hostCall('set_user_pref', { key, value });
