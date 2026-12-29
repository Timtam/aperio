import { useEffect } from 'react';
import { AppState } from 'react-native';

import { hostCall, onSettings, settingsStored } from '@aperio/shared';

import { followBackgroundInterval, initBackgroundSync } from './backgroundSync';

/**
 * Tells the host whether somebody has the app in front. For as long as that is so, it syncs
 * and reads the accounts by itself, on the one refresh interval; what is changed here is sent
 * a moment later, and once more as the app is left. Between the stays the system may start a
 * round (`backgroundSync.ts`). Mount once at the root.
 */
export function useInFront(): void {
  useEffect(() => {
    const tell = (yes: boolean) =>
      hostCall('app_in_front', { yes }).catch((err: unknown) =>
        console.warn('whether the app is in front was not told', err),
      );
    // The system may have started it for a round, with nobody looking.
    if (AppState.currentState !== 'background') void tell(true);
    const sub = AppState.addEventListener('change', (state) => {
      // Not on 'inactive': a glance at the notifications is no leaving.
      if (state === 'active') {
        void tell(true);
        // The system may have lost the task, or allow it only since.
        void followBackgroundInterval();
      } else if (state === 'background') {
        void tell(false);
        void hostCall('send_before_leaving').catch(() => undefined);
      }
    });

    void initBackgroundSync();
    let minutes = settingsStored().refreshMinutes;
    const unfollow = onSettings(() => {
      const now = settingsStored().refreshMinutes;
      if (now === minutes) return;
      minutes = now;
      void followBackgroundInterval();
    });
    return () => {
      sub.remove();
      unfollow();
    };
  }, []);
}
