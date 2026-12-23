// A series created in steps (decisions 202-213, 227, 265).
//
// Some calendars take a new series without its deleted and changed
// occurrences, or Aperio does not trust how they take them; the adapter then
// removes and changes them again one by one and checks the result — which can
// take up to a minute. The calendar says so on its row
// (`recurrence_capabilities.deletions_in_steps`, from the adapter's manifest),
// and every surface that creates such a series shows a "please wait" dialog
// while it runs: decided here, once.

import type { EventZoneCalendar } from './generated/EventZoneCalendar';
import type { RecurrenceCapabilities } from './generated/RecurrenceCapabilities';
import type { EndsByDateCalendar } from './recurrence';

/** The calendar a series is created in, as far as this asks; for a duplicate,
 *  which stays in its calendar, also the calendar its end is read from. A
 *  move, a copy and a duplicate also judge the zones they write by its facts
 *  about zones (`zonesWrittenInto`, K2); one it lacks reads the core's
 *  default. */
export interface StepWriteTarget
  extends Partial<Pick<EventZoneCalendar, 'time_zones' | 'end_zone' | 'occurrence_zone' | 'clears_zone'>> {
  recurrence_capabilities?:
    | (Pick<RecurrenceCapabilities, 'deletions_in_steps'> &
        Partial<
          Pick<
            RecurrenceCapabilities,
            'ends_by_date' | 'frequencies' | 'takes_changed_occurrences'
          >
        >)
    | null;
}

/** The recurrence a series is created with, as far as this asks. */
export interface StepWriteRecurrence {
  rrule?: string | null;
  exceptions?: readonly unknown[] | null;
}

/**
 * Whether CREATING this series in that calendar runs in steps that can take up
 * to a minute: the calendar's adapter writes a new series' deleted and changed
 * occurrences one by one, and the series carries some. `changed` are the
 * changed ones that go along (`carriedOccurrences`). Asked only where a series
 * is created — a split's new part, a move, a copy, a duplicate, the editor's
 * calendar change —, never for a save in place (265).
 *
 * Deletions before today are not written again (263), and the adapter decides
 * which those are; a series whose deletions all lie in the past still shows
 * the dialog, briefly.
 */
export function createsInSteps(
  target: StepWriteTarget | null | undefined,
  recurrence: StepWriteRecurrence | null | undefined,
  changed: readonly unknown[] = [],
): boolean {
  return Boolean(
    target?.recurrence_capabilities?.deletions_in_steps &&
      recurrence?.rrule &&
      (recurrence.exceptions?.length ?? 0) + changed.length > 0,
  );
}

/** A create, as far as `createRunsInSteps` asks. */
export interface StepWriteCreate {
  recurrence?: StepWriteRecurrence | null;
  keeps_invitation?: boolean;
}

/**
 * Whether this CREATE runs in steps in that calendar (`createsInSteps`) —
 * never one that keeps someone else's meeting from a file as theirs (I6): its
 * deletions go in with the request that creates it (Exchange then sends the
 * reply, moves it and reads it back; Google imports it in one call), and
 * nothing is removed one occurrence at a time. Only where the surface knew
 * the account's address (`own`): without it a meeting read as someone else's
 * may be the account's own, which the adapter, asking for itself, then writes
 * in steps (review round 22 of #128).
 */
export function createRunsInSteps(
  target: StepWriteTarget | null | undefined,
  create: StepWriteCreate,
  own: string | null | undefined,
): boolean {
  const theirs = create.keeps_invitation === true && Boolean(own?.trim());
  return !theirs && createsInSteps(target, create.recurrence);
}

/**
 * How a surface waits for a write: `write` runs either way; where `inSteps`
 * holds, the surface shows its "please wait" dialog while it runs and closes it
 * before the promise settles, so whatever the caller says or opens next comes
 * after the dialog is gone.
 */
export type StepWriteWait = <T>(inSteps: boolean, write: () => Promise<T>) => Promise<T>;

/** A surface without a dialog: the write just runs. */
export const writeWithoutWaiting: StepWriteWait = (_inSteps, write) => write();

/**
 * How a move, a copy or a duplicate waits while it creates a series in steps
 * (decisions 227, 265): the surface's wait, and the row of the calendar it
 * writes to. Absent, the write just runs.
 *
 * `source` is the row of the calendar the carried series is read from: where
 * it stores a series' end as a date (`recurrence.ends_by_date`), an end the
 * 105a guard alone reads as a cut counts through its own date, and the series
 * is carried so (`carriedEnd`, DESIGN-series-time-zone.md, 140a). Absent, the
 * end keeps the 105a reading.
 */
export interface StepWriteOptions {
  wait?: StepWriteWait;
  target?: StepWriteTarget | null;
  source?: EndsByDateCalendar | null;
}

/** Marks a failure a surface already said in its "please wait" dialog. */
const SHOWN_IN_NOTICE = Symbol.for('aperio.stepWrite.shownInNotice');

/**
 * The failure as thrown, marked as said on screen: the "please wait" dialog of
 * a surface without a dialog of its own (a drop in the sidebar, Ctrl+D) turns
 * into the notice that says it (decision 210), and the caller does not say it
 * a second time.
 */
export function markShownInNotice(err: unknown): unknown {
  const carrier = typeof err === 'object' && err !== null ? err : new Error(String(err));
  (carrier as Record<symbol, unknown>)[SHOWN_IN_NOTICE] = true;
  return carrier;
}

/** Whether a surface already said this failure in its notice. */
export function shownInNotice(err: unknown): boolean {
  return (
    typeof err === 'object' &&
    err !== null &&
    (err as Record<symbol, unknown>)[SHOWN_IN_NOTICE] === true
  );
}
