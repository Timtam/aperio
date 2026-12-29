// The day it is, and the tasks of a day put between its appointments. Which tasks a day
// has, and at what time, comes with the calendar window (`calendarWindow.ts`).

import type { DayTaskEntry } from './calendarWindow';
import type { Task } from './types';

/**
 * Local `YYYY-MM-DD` for today.
 *
 * Built from the local wall-clock (getFullYear/getMonth/getDate), NOT a
 * `toISOString().slice(0, 10)` — a UTC slice would roll the day over at the
 * wrong moment and mis-bucket the Upcoming/Deferred gate (DESIGN §9.12) and the
 * "resurfaces on" due text near midnight.
 *
 * It stays on this side: the core takes the day as a parameter
 * (`tests/core_contracts.rs`).
 */
export function todayIsoKey(): string {
  const d = new Date();
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

// ──────────────────────────── Rendering helpers ─────────────────────────────

/**
 * Item types that can appear in a day's time-sorted grid lane. The
 * views render an event chip for `kind: 'event'` and a task chip for
 * `kind: 'task'`, sharing the per-day time column so 09:30 events and
 * 09:45 task deadlines line up the way the user expects.
 */
export type DayGridItem<TEvent> =
  | { kind: 'event'; event: TEvent; sortKey: number }
  | { kind: 'task'; task: Task; entry: DayTaskEntry; sortKey: number };

/**
 * Merge events and timed tasks into a single chronologically sorted
 * list for one day. Untimed tasks (entries whose `time` is null) are
 * returned in a second array so the caller can render them in the
 * existing untimed lane below the grid. A task item keeps its entry, so a
 * chip reads its time, block end and deadline marker from the core's row.
 *
 * `eventTime(event)` returns the event's start as epoch-ms. Composing a task's
 * `HH:MM` on this day into the same scale goes through the local `Date`, so a
 * daylight-saving jump still lands at the user's perceived local time — which
 * is why this is rendering, on this side, and not a rule in the core.
 */
export function mergeDayItems<TEvent>(
  events: TEvent[],
  entries: readonly DayTaskEntry[],
  dayIsoKey: string,
  eventTime: (e: TEvent) => number,
): { timed: DayGridItem<TEvent>[]; untimed: DayTaskEntry[] } {
  const timed: DayGridItem<TEvent>[] = events.map((event) => ({
    kind: 'event' as const,
    event,
    sortKey: eventTime(event),
  }));
  const untimed: DayTaskEntry[] = [];
  for (const entry of entries) {
    const time = entry.time;
    if (time === null) {
      untimed.push(entry);
      continue;
    }
    const [hh, mm, ss] = time.split(':').map((n) => Number(n));
    const [y, mo, d] = dayIsoKey.split('-').map((n) => Number(n));
    const ms = new Date(y, mo - 1, d, hh ?? 0, mm ?? 0, ss ?? 0).getTime();
    timed.push({ kind: 'task', task: entry.task, entry, sortKey: ms });
  }
  timed.sort((a, b) => a.sortKey - b.sortKey);
  return { timed, untimed };
}
