import { organizerOf } from './derivedCreate';
import { colourOf } from './eventColour';
import type { DetachOccurrence } from './eventDetach';
import { zonesWrittenInto } from './intoCalendar';
import { inviteWayOf } from './invitationWay';
import { isSeriesOccurrence, occurrenceIsoOf, seriesIdOf } from './recurrence';
import { createsInSteps, type StepWriteWait } from './stepWrite';
import type { CalendarEvent, NewEvent } from './types';
import {
  type AnewReads,
  type AnewSource,
  type AnewTarget,
  type AnewWrite,
  changedOccurrencesOf,
  movesInSteps,
  prepareAnew,
  type PreparedAnew,
} from './writtenAnew';

export type MoveCopyMode = 'move' | 'copy';
/** For a recurring event: act on just the focused occurrence, or the whole
 *  series. Ignored for non-recurring events. */
export type MoveCopyScope = 'occurrence' | 'series';

/** The app's way to its host, as a move or a copy of an event needs it. */
export interface EventAnewHost extends AnewReads<CalendarEvent> {
  create: (event: { calendar_id: string; may_wait: boolean } & NewEvent) => Promise<CalendarEvent>;
  update: (
    event: CalendarEvent,
    previousCalendarId: string,
    beside: Pick<PreparedAnew<CalendarEvent>, 'changed' | 'kept'>,
  ) => Promise<CalendarEvent>;
  detach: (detach: DetachOccurrence) => Promise<CalendarEvent>;
}

/** How a move or a copy goes out. */
export interface MoveCopySteps {
  /** The row as it was made ready for the question (`prepareWrite`): what was asked
   *  about is what is written. */
  prepared: PreparedAnew<CalendarEvent>;
  source: AnewSource | null | undefined;
  target: AnewTarget | null | undefined;
  wait: StepWriteWait;
}

/** Moving, copying and duplicating an event, over the app's way to its host. */
export function eventAnew(host: EventAnewHost) {
  /**
   * Make ready what a move, a copy or a duplicate of `event` writes, with what
   * it loses, for the question before it; hand the answer on as
   * `steps.prepared`, so the write sends exactly that row (`prepareAnew`).
   */
  function prepareWrite(event: CalendarEvent, as: AnewWrite): Promise<PreparedAnew<CalendarEvent>> {
    return prepareAnew(event, as, host);
  }

  /**
   * Move or copy an event to another calendar, honouring the recurrence scope
   * (DESIGN.md §7.5 — "Nur diesen Termin" vs. "Gesamte Serie").
   *
   *  - **series** → move the master row, or copy it with its recurrence rule. The
   *    previous `calendar_id` is the cross-adapter move hint, so external adapters
   *    reroute as create+delete rather than PUT-to-a-nonexistent-resource.
   *  - **occurrence** → create a STANDALONE single event (no recurrence) at the
   *    occurrence's concrete time on the target. A MOVE detaches it: the core
   *    takes its slot out of the series once the event stands, so a failed create
   *    never silently drops the occurrence.
   *
   * `occurrence` scope only takes effect for an actual expanded occurrence; a
   * plain master row falls back to whole-series behaviour. The whole series is
   * moved or copied as the series, for which `prepareWrite` loads the master: a
   * row of a series starts at that occurrence, and an override carries no rule.
   *
   * Returns the row as it stands in the target, or waits for it (`pending`):
   * where its original is still there, it carries `original_left_in` (decision
   * 277), for the surface to say.
   *
   * The row written takes the zones the core gives for `steps.target`
   * (`zonesWrittenInto`; a row with times none where the calendar stores none,
   * K7); where the target cannot store them this throws
   * `IntoCalendarRefusedError` before anything is written, an occurrence's
   * deletion included (K2).
   */
  async function moveOrCopyEvent(
    event: CalendarEvent,
    targetCalendarId: string,
    mode: MoveCopyMode,
    scope: MoveCopyScope,
    { prepared, source, target, wait }: MoveCopySteps,
  ): Promise<CalendarEvent> {
    const { row, changed, kept } = prepared;
    const asOccurrence = scope === 'occurrence' && isSeriesOccurrence(event);
    // Judged before anything is written (K2): one occurrence as the single it
    // becomes, on the zones it stood on (E6, T9); a series with the zones it
    // repeats on (T1).
    const zones = zonesWrittenInto(row, target, asOccurrence);

    // Whole-series move is the only path that updates the existing row in place.
    // Everything else creates a row on the target.
    if (mode === 'move' && !asOccurrence) {
      // The other calendar creates the series anew: in steps where it writes its
      // deleted and changed occurrences so (decisions 227, 265) and the account
      // does not move it itself.
      return wait(movesInSteps(row, source, target, changed), () =>
        host.update({ ...row, ...zones, calendar_id: targetCalendarId }, row.calendar_id, {
          changed,
          kept,
        }),
      );
    }

    const anew = {
      calendar_id: targetCalendarId,
      title: row.title,
      description: row.description,
      location: row.location,
      start: row.start,
      end: row.end,
      all_day: row.all_day,
      // Occurrence scope detaches into a single event; series keeps the rule.
      recurrence: asOccurrence ? null : row.recurrence,
      ...changedOccurrencesOf(changed),
      ...zones,
      ...colourOf(row),
      reminders: row.reminders,
      sound: row.sound,
      attendees: row.attendees,
      ...organizerOf(row),
      ...inviteWayOf(row),
      may_wait: true,
    };
    const slot = mode === 'move' ? occurrenceIsoOf(event) : null;
    if (slot != null) {
      return host.detach({
        calendar_id: event.calendar_id,
        series: seriesIdOf(event),
        occurrence: slot,
        event: anew,
      });
    }
    return wait(!asOccurrence && createsInSteps(target, row.recurrence, changed), () =>
      host.create(anew),
    );
  }

  return { prepareWrite, moveOrCopyEvent };
}
