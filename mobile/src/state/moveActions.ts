// "Move or copy an item to another container" primitives — the RN port of the
// desktop moveActions, minus the drag-and-drop payloads (mobile has no DnD).
// Pure async functions over the cal-ffi bridge; the MoveCopyModal drives them.

import type { Task } from '@aperio/shared';
import {
  type AnewOptions,
  type AnewReads,
  type AnewWrite,
  changedOccurrencesOf,
  copyFamily,
  createsInSteps,
  colourOf,
  type FamilyTarget,
  isSeriesOccurrence,
  moveFamily,
  movesInSteps,
  occurrenceIsoOf,
  organizerOf,
  inviteWayOf,
  prepareAnew,
  type PreparedAnew,
  seriesIdOf,
  removeOriginalAfterCopy,
  writeWithoutWaiting,
  zonesWrittenInto,
} from '@aperio/shared';

import {
  addEventExdate,
  createEvent,
  getEventById,
  getWholeSeries,
  settleEvent,
  updateEvent,
  type CalendarEvent,
} from '../api/calendar';
import { createTask, updateTask } from '../api/client';

const anewReads: AnewReads<CalendarEvent> = { getEventById, getWholeSeries };

/**
 * Make ready what a move or a copy of `event` writes, with what it loses, for
 * the question before it; hand the answer on as `steps.prepared`, so the write
 * sends exactly that row (`prepareAnew`). Mirrors the desktop.
 */
export function prepareWrite(
  event: CalendarEvent,
  as: AnewWrite,
): Promise<PreparedAnew<CalendarEvent>> {
  return prepareAnew(event, as, anewReads);
}

export type MoveCopyMode = 'move' | 'copy';
/** For a recurring event: act on just the focused occurrence, or the whole
 *  series. Ignored for non-recurring events. */
export type MoveCopyScope = 'occurrence' | 'series';

/**
 * Pull a deferred task into the active backlog now by clearing its
 * `resurface_date` (DESIGN §9.12) — the mobile twin of the desktop's "Bring to
 * backlog" chip action. The existing update bridge writes `resurface_date`
 * verbatim, so a null clears it (no dedicated bridge needed).
 */
export async function surfaceTaskNow(task: Task): Promise<Task> {
  return updateTask({ ...task, resurface_date: null }, { before: task, mayWait: true });
}

/**
 * Move or copy a task with its whole family (`descendantsOf`) to another list:
 * the phone's writes for `moveFamily` and `copyFamily`.
 *
 * The moved rows, for what the surface says; a copy deletes nothing and gives
 * none back.
 */
export async function moveOrCopyTask(
  task: Task,
  family: readonly Task[],
  target: FamilyTarget,
  mode: MoveCopyMode,
): Promise<Task[]> {
  if (mode === 'move') return moveFamily(task, family, target, updateTask);
  await copyFamily(task, family, target, createTask);
  return [];
}

/**
 * Move or copy an event to another calendar, honouring the recurrence scope
 * (DESIGN.md §7.5 — "Only this event" vs. "Entire series").
 *
 *  - **series** → move the master row in place (external adapters reroute via
 *    the move hint), or copy it with its recurrence rule.
 *  - **occurrence** → create a STANDALONE single event (no recurrence) at the
 *    occurrence's concrete time on the target. For a MOVE we then EXDATE the
 *    source series so the instance is detached — created first, excluded second,
 *    so a failed create never silently drops the occurrence.
 *
 * Occurrence scope only takes effect for an actual expanded occurrence; a plain
 * master row falls back to whole-series behaviour.
 *
 * The whole series is moved or copied as the series: a row of a series (an
 * expanded occurrence, or a provider override) starts at that occurrence and
 * an override carries no rule, so the master is loaded. Written from the row,
 * the series started at that occurrence and could lose its rule.
 *
 * Returns the moved row of a whole-series move, the one write that deletes an
 * original: where that is still there, the row carries `original_left_in`
 * (decision 277), for the surface to say. `null` for everything else.
 *
 * The row written takes the zones the core gives for `steps.target`
 * (`zonesWrittenInto`; a row with times none where the calendar stores none,
 * K7); where the target
 * cannot store them this throws `IntoCalendarRefusedError` before anything
 * is written, an occurrence's deletion included (K2). Mirrors the desktop.
 */
export async function moveOrCopyEvent(
  event: CalendarEvent,
  targetCalendarId: string,
  mode: MoveCopyMode,
  scope: MoveCopyScope = 'series',
  steps: AnewOptions<CalendarEvent> = {},
): Promise<CalendarEvent | null> {
  const asOccurrence = scope === 'occurrence' && isSeriesOccurrence(event);
  // The other calendar creates the series anew: in steps where it writes its
  // deleted and changed occurrences so (decisions 227, 265) and the account
  // does not move it itself. Mirrors the desktop.
  const wait = steps.wait ?? writeWithoutWaiting;
  const { row: source, changed } =
    steps.prepared ?? (await prepareWrite(event, { ...steps, mode, scope }));

  if (mode === 'move' && !asOccurrence) {
    const zones = zonesWrittenInto(source, steps.target);
    return wait(movesInSteps(source, steps.source, steps.target, changed), () =>
      updateEvent(
        { ...source, ...zones, calendar_id: targetCalendarId },
        source.calendar_id,
        { changed },
      ),
    );
  }

  // Judged before anything is written (K2): one occurrence as the single it
  // becomes, on the zones it stood on (E6, T9); a series with the zones it
  // repeats on (T1).
  const zones = zonesWrittenInto(source, steps.target, asOccurrence);
  if (mode === 'move') {
    await settleEvent(seriesIdOf(event), event.calendar_id);
  }
  const created = await wait(
    !asOccurrence && createsInSteps(steps.target, source.recurrence, changed),
    () =>
      createEvent(
        {
          calendar_id: targetCalendarId,
          title: source.title,
          description: source.description,
          location: source.location,
          start: source.start,
          end: source.end,
          all_day: source.all_day,
          // Occurrence scope detaches into a single event; series keeps the
          // rule. Mirrors the desktop.
          recurrence: asOccurrence ? null : source.recurrence,
          ...changedOccurrencesOf(changed),
          ...zones,
          ...colourOf(source),
          reminders: source.reminders,
          sound: source.sound,
          attendees: source.attendees,
          ...organizerOf(source),
          ...inviteWayOf(source),
        },
      ),
  );

  if (mode === 'move' && asOccurrence) {
    const occIso = occurrenceIsoOf(event);
    if (occIso) {
      // The copy stands: a busy provider that kept the original is said as a
      // move whose original stayed, naming its calendar; any other failure
      // never reads as "nothing was changed" (decision 277). Mirrors the
      // desktop.
      const removed = await removeOriginalAfterCopy('source-delete', () =>
        addEventExdate(seriesIdOf(event), occIso, event.calendar_id),
      );
      if (!removed) {
        const left = { container: event.calendar_id, deletion: 'busy' as const };
        return { ...created, original_left_in: left };
      }
    }
  }
  return null;
}
