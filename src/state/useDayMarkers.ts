import { useCallback, useEffect, useState } from 'react';

import { errorMessage, onHostEvent, type DayMarker } from '@aperio/shared';

import { listDayMarkers } from '../api/client';

/**
 * The day-marker vocabulary, loaded once per consumer.
 *
 * A hook of its own rather than another field on the calendar store: the
 * vocabulary is a handful of rows that only two surfaces read (the settings
 * panel that edits it, and the dialog that ticks a day with it), and neither
 * is on the launch path. Threading it through the store would put it in every
 * render that store touches for no gain.
 *
 * `loading` starts true so a consumer never renders "no markers yet" during
 * the first read — that message is an invitation to create one, and showing it
 * to somebody who has ten would be a lie.
 */
export function useDayMarkers(): {
  markers: DayMarker[];
  loading: boolean;
  error: string | null;
  refresh: () => Promise<void>;
  /** Show the list a write answered. */
  replace: (next: DayMarker[]) => void;
} {
  const [markers, setMarkers] = useState<DayMarker[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setMarkers(await listDayMarkers());
      setError(null);
    } catch (err) {
      // Keep whatever is already on screen: an empty list here would read as
      // "you have no markers", which is a different statement from "the read
      // failed".
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // Any write, from this app or from another device, means re-read. The
  // vocabulary is a handful of rows, so re-reading all of it beats keeping a
  // second copy in step.
  useEffect(() => onHostEvent('day_markers', () => void refresh()), [refresh]);

  return { markers, loading, error, refresh, replace: setMarkers };
}
