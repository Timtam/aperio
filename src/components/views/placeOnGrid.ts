import {
  type CalendarView,
  type DayGridItem,
  type GridItem,
  rowOf,
} from '@aperio/shared';

import type { CalendarEvent, Task } from '../../api/types';

/** What an item of a day takes up on its hour grid. An all-day event has no hour: it is
 *  drawn above the grid, and only the list names it here. */
export function placeOnGrid(
  item: DayGridItem<CalendarEvent, Task>,
  view: CalendarView,
  dayKey: string,
): GridItem | null {
  if (item.kind === 'task') return { time: item.entry.time, endTime: item.entry.endTime };
  const row = item.event.all_day ? undefined : rowOf(view, item.event, dayKey);
  return row === undefined ? null : { startMin: row.startMin, endMin: row.endMin };
}
