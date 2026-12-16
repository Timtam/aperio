import { type FieldInstant, newEventStart, newEventZones } from '@aperio/shared';

import type { Calendar } from '../api/calendar';

/**
 * The zones the phone's quick add writes (E1, DESIGN-event-time-zone.md, 3.1):
 * the core's default for this device and the chosen calendar, at both edges,
 * or none where the core gives none (T10). Magic Tap and every "+ new event"
 * land in quick add, so this is their rule too. Mirrors the desktop's quick
 * add.
 *
 * The screen reads its calendars once when it opens; a save before that read
 * has landed reads them here once more, so the calendar's facts decide and
 * not the core's "every zone" for a calendar it was never told about. Only
 * where neither read finds the row does the core decide without it.
 */
export async function quickAddZones(
  calendarId: string,
  loaded: readonly Calendar[],
  list: () => Promise<Calendar[]>,
): Promise<{ tzid: string | null; end_tzid: string | null }> {
  const row =
    loaded.find((c) => c.id === calendarId) ??
    (await list().catch(() => [] as Calendar[])).find((c) => c.id === calendarId);
  return newEventZones(row ?? null);
}

/** What the phone's quick add saves, or the typed start it refuses. */
export type QuickAddTimes =
  | {
      kind: 'save';
      start: string;
      end: string;
      zones: { tzid: string | null; end_tzid: string | null };
    }
  | { kind: 'refuse'; typed: Exclude<FieldInstant, { kind: 'at' }> };

/**
 * The zones (`quickAddZones`) and the hour a quick add saves: the typed date
 * and time read on the clock of the zone it gets, as the editor reads them
 * (`newEventStart`, H5), so a time that clock skips is refused instead of
 * read an hour on ("Nach Stufe 3: kleine Reste", R1). Mirrors the desktop's
 * quick add.
 */
export async function quickAddTimes(
  calendarId: string,
  loaded: readonly Calendar[],
  list: () => Promise<Calendar[]>,
  date: string,
  time: string,
): Promise<QuickAddTimes> {
  const zones = await quickAddZones(calendarId, loaded, list);
  const typed = newEventStart(date, time, zones.tzid);
  if (typed.kind !== 'at') return { kind: 'refuse', typed };
  const start = new Date(typed.at);
  return {
    kind: 'save',
    start: start.toISOString(),
    end: new Date(start.getTime() + 60 * 60 * 1000).toISOString(),
    zones,
  };
}
