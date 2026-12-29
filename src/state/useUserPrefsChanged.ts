import { useEffect, useRef } from 'react';
import { onHostEvent } from '@aperio/shared';

/**
 * Run `onChanged` when a sync round wrote one of `keys` into `user_prefs`.
 *
 * What is stored beside the settings proper (`shared/settings.ts`), for one
 * calendar say, is read once and held in memory. Without this, a change on
 * another device sat in SQLite while this app went on showing the old value
 * until the next launch.
 *
 * The host tells `settings` with the keys a round actually
 * applied (`SyncRoundReport::settings_keys`), and only when there were any, so
 * a quiet round costs nothing here. A listener filters for its own keys.
 *
 * `keys` may be a fresh array on every render; it is read through a ref, so
 * the listener is subscribed once and callers need no `useMemo`. Same for the
 * handler.
 */
export function useUserPrefsChanged(
  keys: readonly string[],
  onChanged: (changed: string[]) => void,
): void {
  const keysRef = useRef(keys);
  keysRef.current = keys;
  const handlerRef = useRef(onChanged);
  handlerRef.current = onChanged;

  useEffect(
    () =>
      onHostEvent('settings', (changed) => {
        const mine = changed.filter((key) => keysRef.current.includes(key));
        if (mine.length > 0) handlerRef.current(mine);
      }),
    [],
  );
}
