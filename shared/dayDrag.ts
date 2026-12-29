// A drag onto another day (`cal_core::day_drag`).
//
// The phone moves no event in its views; the desktop's drags ask here.

import { coreRule } from './core';
import { instant, localTimeZone } from './recurrence';

/**
 * A single, or one occurrence, dropped on the device's day `target`: its new start and
 * end. `null` where its start or end names no instant.
 */
export function droppedOnDay(
  event: { start: string; end: string; all_day?: boolean | null; tzid?: string | null },
  target: string,
): { start: string; end: string } | null {
  const { start, end, all_day, tzid } = event;
  if (!Number.isFinite(Date.parse(start)) || !Number.isFinite(Date.parse(end))) return null;
  const own = { start, end, all_day: all_day === true, tzid: tzid ?? null };
  const moved = coreRule('dropped_on_day', own, target, localTimeZone());
  return { start: instant(moved.start), end: instant(moved.end) };
}
