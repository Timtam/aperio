import { newEventZones } from '@aperio/shared';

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
