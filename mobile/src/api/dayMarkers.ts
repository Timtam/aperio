// Day markers: your own words for what a day was like. On this device, and through the
// sync on your others; no provider knows of them.

import { hostCall, type DayMarker } from '@aperio/shared';

export type { DayMarker };

export const listDayMarkers = (): Promise<DayMarker[]> => hostCall('list_day_markers');

/** Bring a marker to a place in the list, 0 being the first. Answers the list as it is
 *  then. */
export const moveDayMarker = (id: string, to: number): Promise<DayMarker[]> =>
  hostCall('move_day_marker', { id, to });
