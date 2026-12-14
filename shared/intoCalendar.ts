// A row going into another calendar outside an editor (DESIGN-event-time-zone.md,
// Stufe 3, 3.4: K2, K7).
//
// A copy, a move or a duplicate writes a row into a calendar: a series' head
// (the loaded master), a single, or one occurrence as the single it becomes
// there. Before anything is written the core judges that row against the
// calendar (`zonesIntoCalendar`, the editor's rule for a move to another
// calendar): the zones it writes, or why the calendar cannot take them. A
// refused row writes nothing, an occurrence's deletion included (E4 instead
// of F3). The surfaces word the refusal with `intoCalendarRefusalText`.

import { zonesIntoCalendar, calendarZoneFacts } from './eventZoneForm';
import type { ZoneSaveRefusal } from './generated/ZoneSaveRefusal';
import { occurrenceZonesToSave } from './seriesZoneForm';
import { intoCalendarRefusalText, type IntoCalendarWay } from './zoneEdgeText';

type Translate = (key: string, vars?: Record<string, unknown>) => string;

/** The row a copy, a move or a duplicate writes, as far as the judgment
 *  reads it. */
export interface RowIntoCalendar {
  tzid?: string | null;
  end_tzid?: string | null;
  all_day: boolean;
  recurrence?: { rrule: string } | null;
  zones_read_only?: boolean;
}

/** The calendar a row goes into, as far as the judgment reads it: its row,
 *  or `null` where it is not known (the core then reads every default). */
export type CalendarIntoWhich = Parameters<typeof calendarZoneFacts>[0];

/**
 * A copy, a move or a duplicate the calendar cannot take for its zones (K2):
 * thrown before anything is written, with the core's refusal for the surface
 * to word (`intoCalendarRefusalText`).
 */
export class IntoCalendarRefusedError extends Error {
  readonly refusal: ZoneSaveRefusal;
  constructor(refusal: ZoneSaveRefusal) {
    super(`the calendar cannot take this event's zones (${refusal.reason})`);
    this.name = 'IntoCalendarRefusedError';
    this.refusal = refusal;
  }
}

/**
 * What a surface says for a failed copy, move or duplicate that the calendar
 * refused for its zones (`IntoCalendarRefusedError`), worded for `way`;
 * `null` for any other failure.
 */
export function intoCalendarFailureText(err: unknown, way: IntoCalendarWay, t: Translate): string | null {
  return err instanceof IntoCalendarRefusedError ? intoCalendarRefusalText(err.refusal, way, t) : null;
}

/**
 * The row judged: `row` itself (a series' head or a single), or with
 * `asOccurrence` one occurrence as the single it becomes, without its rule
 * and on the zones it stood on (`occurrenceZonesToSave`, E6, T9; none where
 * it is all-day).
 */
function judgedRow(row: RowIntoCalendar, asOccurrence: boolean): RowIntoCalendar {
  if (!asOccurrence) return row;
  return {
    ...row,
    recurrence: null,
    ...occurrenceZonesToSave({ row, allDay: row.all_day, openedAllDay: row.all_day }),
  };
}

/**
 * Why `calendar` cannot take `row` for its zones, or `undefined` where it
 * can: what a surface says before it asks anything (K2). `asOccurrence` as
 * for `zonesWrittenInto`.
 */
export function intoCalendarRefusalOf(
  row: RowIntoCalendar,
  calendar: CalendarIntoWhich,
  asOccurrence = false,
): ZoneSaveRefusal | undefined {
  return zonesIntoCalendar(judgedRow(row, asOccurrence), calendar).refusal;
}

/**
 * The zones a copy, a move or a duplicate writes `row` with in `calendar`
 * (K2, K7): the core's, each edge's zone as the row carries it; a row with
 * times goes without them into a calendar without zones, an all-day row keeps
 * the zones it carries (46a, 47a). `asOccurrence` judges one occurrence as
 * the single it becomes (no rule, the zones it stood on). Throws
 * `IntoCalendarRefusedError` where the calendar cannot take them, so the
 * caller writes nothing.
 */
export function zonesWrittenInto(
  row: RowIntoCalendar,
  calendar: CalendarIntoWhich,
  asOccurrence = false,
): { tzid: string | null; end_tzid: string | null } {
  const saved = zonesIntoCalendar(judgedRow(row, asOccurrence), calendar);
  if (saved.refusal) throw new IntoCalendarRefusedError(saved.refusal);
  return { tzid: saved.tzid, end_tzid: saved.end_tzid };
}
