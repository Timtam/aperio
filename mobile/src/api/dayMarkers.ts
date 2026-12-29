// Day markers: your own words for what a day was like. On this device, and through the
// sync on your others; no provider knows of them.

import { hostCall, type DayMarker } from '@aperio/shared';

export type { DayMarker };

export const listDayMarkers = (): Promise<DayMarker[]> => hostCall('list_day_markers');

export const createDayMarker = (
  name: string,
  symbol: string | null,
  colorLabel: string | null,
): Promise<DayMarker> =>
  hostCall('create_day_marker', { name, symbol, color_label: colorLabel });

/** Save a marker's name, symbol and colour. */
export const updateDayMarker = (marker: DayMarker): Promise<DayMarker> =>
  hostCall('update_day_marker', { marker });

/** Bring a marker to a place in the list, 0 being the first. Answers the list as it is
 *  then. */
export const moveDayMarker = (id: string, to: number): Promise<DayMarker[]> =>
  hostCall('move_day_marker', { id, to });

/** Remove a marker. The days keep their record; it is said and shown no more. */
export const deleteDayMarker = (id: string): Promise<void> =>
  hostCall('delete_day_marker', { id });
