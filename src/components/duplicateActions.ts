import {
  type AnewOptions,
  changedOccurrencesOf,
  createsInSteps,
  colourOf,
  eventWriteErrorMessage,
  eventWriteLeftover,
  intoCalendarFailureText,
  organizerOf,
  inviteWayOf,
  taskCopy,
  writeFailureSentence,
  writeWithoutWaiting,
  SeriesNotLoadedError,
  zonesWrittenInto,
} from '@aperio/shared';

import {
  createEvent as apiCreateEvent,
  createTask as apiCreateTask,
} from '../api/client';
import type { CalendarEvent, Task } from '../api/types';
import { prepareWrite } from '../state/moveActions';
import { withWaiting } from '../state/waitingWords';

// ────────────────────────────────────────────────────────────────────────────
// Duplicate helpers — used by Ctrl+D, no dialog needed.
// ────────────────────────────────────────────────────────────────────────────

/**
 * Duplicate an appointment into its own calendar. Any row of a series — an
 * expanded occurrence, a provider's row for a changed occurrence, the master —
 * duplicates the WHOLE series from its own start (decision 260), as a copy
 * into the same calendar does: with its real deletions only and its zone as
 * the source has it (`prepareWrite`, decisions 259, 262). Written from the
 * occurrence, it started there and its COUNT ran on past the series' end.
 * Answers with what it wrote from, so the sentence names that, and with the
 * copy, which may wait. Its end is settled on its own calendar first
 * (`carriedEnd`, 140a): `steps.source`, or the target, which is the same
 * calendar.
 *
 * The copy takes the zones the core gives for `steps.target`
 * (`zonesWrittenInto`); where even its own calendar cannot store them (a
 * zone read from a definition without a name it keeps, 279) this throws
 * `IntoCalendarRefusedError` and writes nothing (K2).
 */
export async function duplicateEvent(
  event: CalendarEvent,
  steps: AnewOptions<CalendarEvent> = {},
): Promise<{ source: CalendarEvent; created: CalendarEvent }> {
  const { row: source, changed } =
    steps.prepared ??
    (await prepareWrite(event, {
      mode: 'duplicate',
      source: steps.source ?? steps.target,
      target: steps.target,
    }));
  const zones = zonesWrittenInto(source, steps.target);
  // A series whose calendar writes a new series' deleted and changed
  // occurrences in steps is waited for (decisions 227, 265).
  const created = await (steps.wait ?? writeWithoutWaiting)(
    createsInSteps(steps.target, source.recurrence, changed),
    () =>
      apiCreateEvent(
        {
          calendar_id: source.calendar_id,
          title: source.title,
          description: source.description,
          location: source.location,
          start: source.start,
          end: source.end,
          all_day: source.all_day,
          recurrence: source.recurrence,
          ...changedOccurrencesOf(changed),
          ...zones,
          ...colourOf(source),
          reminders: source.reminders,
          sound: source.sound,
          attendees: source.attendees,
          ...organizerOf(source),
          ...inviteWayOf(source),
          may_wait: true,
        },
      ),
  );
  return { source, created };
}

/**
 * What a duplicate says: the appointment written, by its own title — a
 * changed occurrence's row may carry another — and, for a series, that the
 * whole series was duplicated (decision 260).
 */
export function duplicatedSentence(
  source: CalendarEvent,
  t: (key: string, values?: Record<string, unknown>) => string,
): string {
  return t(source.recurrence?.rrule ? 'actions.duplicatedSeries' : 'actions.duplicated', {
    title: source.title,
  });
}

/**
 * What a failed duplicate says (decision 261): the series that could not be
 * loaded, as a move says it, a zone its calendar cannot store with the way
 * out in the event (K2), or the reason in words.
 */
export function duplicateFailedSentence(
  err: unknown,
  title: string,
  t: (key: string, values?: Record<string, unknown>) => string,
): string {
  if (err instanceof SeriesNotLoadedError) {
    return t('dialogs.event.seriesLoadFailed', { title });
  }
  const refused = intoCalendarFailureText(err, 'duplicate', t);
  if (refused) return refused;
  // A new series that may stand: said so, and not to be done again (210).
  // Any other leftover says its own sentence.
  const leftover = eventWriteLeftover(err);
  if (leftover?.leftover === 'created-may-stand') return t('actions.copyMayStand', { title });
  if (leftover) return eventWriteErrorMessage(err, t);
  return writeFailureSentence('actions.duplicateFailed', err, t, 'reason', { title });
}

/** A flat copy in the same list, with its section and its people. It may wait. */
export const duplicateTask = (task: Task): Promise<Task> =>
  apiCreateTask(taskCopy(task, { parent_id: null }), { mayWait: true });

/**
 * Ctrl+D and the context menu's Duplicate on a task: a flat copy in the same
 * list, said either way — a failure in words, never an unhandled rejection or
 * the console alone (decision 273). The list reads again both ways: the copy
 * shows at once, and one that may stand shows on the next read.
 */
export async function duplicateTaskAndSay(
  task: Task,
  {
    announce,
    invalidateData,
    t,
  }: {
    announce: (message: string) => void;
    invalidateData: () => void;
    t: (key: string, values?: Record<string, unknown>) => string;
  },
): Promise<void> {
  try {
    const created = await duplicateTask(task);
    invalidateData();
    announce(await withWaiting(t('actions.duplicated', { title: task.title }), [created], t));
  } catch (err) {
    invalidateData();
    announce(duplicateFailedSentence(err, task.title, t));
  }
}
