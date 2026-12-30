import type { DayGridItem, GridItem } from '@aperio/shared';

/** What an item of a day takes up on its hour grid. An all-day event has no hour: it is
 *  drawn above the grid, and only the list names it here. */
export function placeOnGrid(item: DayGridItem): GridItem | null {
  if (item.kind === 'task') return { time: item.entry.time, endTime: item.entry.endTime };
  const { event, startMin, endMin } = item.row;
  return event.all_day ? null : { startMin, endMin };
}
