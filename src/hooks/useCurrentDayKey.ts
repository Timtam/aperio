import { useEffect, useState } from 'react';

import { todayIsoKey } from '../intl/taskDay';

/**
 * The local `YYYY-MM-DD` for today, refreshed every minute so the
 * value updates when the date rolls over without a window reload.
 *
 * Aperio is the kind of app that gets left running for days at a
 * time (calendar + task hub on a desktop).
 *
 * Returns a stable reference between ticks where the date hasn't
 * changed, so downstream effects don't re-run on every minute.
 */
export function useCurrentDayKey(): string {
  const [key, setKey] = useState(todayIsoKey);
  useEffect(() => {
    const interval = window.setInterval(() => {
      const next = todayIsoKey();
      setKey((prev) => (prev === next ? prev : next));
    }, 60_000);
    return () => window.clearInterval(interval);
  }, []);
  return key;
}
